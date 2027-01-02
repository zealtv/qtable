//! The list of what may be typed at a field's caret (built 2026-12-27), over the window by the word being
//! typed: `text_field` and `tall_text` open it as an edit gives it something to offer. What is on offer, and what
//! each row types, is the engine's answer (`Track::completion`); this draws it and answers its keys.
//!
//! Down and Up move the lit row and stop at the ends; Return and Tab take it; Escape closes the list
//! and leaves the text. Return on a row that is exactly what is typed closes the list and goes on
//! to the field, which commits in the same press. Every other key is the field's, and the list
//! follows what it does. iced gives an open list each event before the window, so neither a key
//! nor a press it takes reaches the key gate, and the field keeps the keyboard.
//!
//! Nothing here runs while no list is open, but for the edit that may open one.
use super::Theme;
use super::help::Source;
use super::measure::{Face, baseline, fit_ellipsis_kept, width_kept};
use super::menu::{self, Anchor, step};
use super::rule::Level;
use crate::style::VALUE_FONT;
use crate::style::detail::{MENU_FRAME, MENU_ROW_HEIGHT, NOTE_TEXT_SIZE, TEXT_SIZE};
use iced::advanced::text::{self, Renderer as _};
use iced::advanced::widget::text::Wrapping;
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, layout, overlay, renderer};
use iced::keyboard::{self, Key, key::Named};
use iced::{Color, Event, Pixels, Point, Rectangle, Renderer, Size, alignment, mouse, touch};
use qtable_engine::model::{Completion, OfferKind, Reference};
use std::ops::Range;

/// The rows in sight.
const ROWS: usize = 8;
/// The room at each side of a row, and between its parts.
const INSET: f32 = 8.0;
const GAP: f32 = 20.0;
/// A group's heading, the first without the line that parts it from the group above.
const HEADING_HEIGHT: f32 = 18.0;
/// The line at the foot, when there is more than is in sight.
const FOOT_HEIGHT: f32 = 16.0;
/// The bar that shows which rows are in sight.
const BAR: f32 = 3.0;
/// The most a text and what it is take, and what a value has.
const TEXT_ROOM: f32 = 240.0;
const WORD_ROOM: f32 = 280.0;
const VALUE_ROOM: f32 = 56.0;
/// Clear of the field's frame.
const CLEAR: f32 = 2.0;
const FOOT: &str = "↑↓ Return or Tab · Esc";

/// Where a field's offers come from, and who hears of the row lit.
pub(crate) trait Offers<M> {
    /// What is on offer in `line` at the byte `caret`.
    fn at(&self, line: &str, caret: usize) -> Option<Completion>;
    /// What `reference` names, as it stands now.
    fn held(&self, reference: &Reference) -> Option<Held>;
    /// Says which offer is lit in `line`; None once the list closes.
    fn lit(&self, source: Source, lit: Option<(&str, &Completion, usize)>) -> M;
    /// Says where in `line` the caret is, for whoever tells its words.
    fn word(&self, _source: Source, _line: &str, _caret: usize) -> Option<M> {
        None
    }
}

/// A Surface value a row reads or writes.
pub(crate) struct Held {
    /// As its Surface shows it.
    pub name: String,
    pub surface: String,
    /// Whether it is an Enum.
    pub chooses: bool,
    /// The number its control holds.
    pub number: f64,
    /// What it reads as.
    pub value: Option<String>,
}

/// A field's completion.
pub(crate) struct Completing<'a, M> {
    offers: Box<dyn Offers<M> + 'a>,
    theme: Theme,
    ask: Option<Box<Ask<'a, M>>>,
}

/// What ⌘? sends, given the line and its caret, as a byte.
type Ask<'a, M> = dyn Fn(&str, usize) -> M + 'a;

impl<'a, M> Completing<'a, M> {
    pub(crate) fn new(offers: impl Offers<M> + 'a, theme: Theme) -> Self {
        Self {
            offers: Box::new(offers),
            theme,
            ask: None,
        }
    }

    /// ⌘? in the field asks for the word at the caret.
    pub(crate) fn asking(mut self, ask: impl Fn(&str, usize) -> M + 'a) -> Self {
        self.ask = Some(Box::new(ask));
        self
    }

    pub(super) fn ask(&self, line: &str, caret: usize) -> Option<M> {
        self.ask.as_ref().map(|ask| ask(line, caret))
    }
}

/// The open list of one field, if it has one.
#[derive(Default)]
pub(super) struct State {
    open: Option<Open>,
    /// Who the Info View hears from, once a row has been lit.
    source: Option<Source>,
    /// Whether a lit row is told, and whether that is out of date.
    told: bool,
    moved: bool,
    /// The line and the caret last told of while it is closed.
    word: Option<(String, usize)>,
    /// Whether a row went in that the field's input hasn't been given.
    ahead: bool,
}

struct Open {
    /// The text and the caret, as a byte of it, that `completion` answers.
    line: String,
    caret: usize,
    completion: Completion,
    cells: Vec<Cells>,
    entries: Vec<Entry>,
    columns: Columns,
    lit: usize,
    /// How far the entries are scrolled.
    scroll: f32,
    /// Not laid out since it opened or a key lit a row, so not yet scrolled to that row.
    fresh: bool,
}

/// What an offer's row says, but for its value.
struct Cells {
    text: String,
    /// The bytes of `text` that are typed.
    typed: Range<usize>,
    word: String,
    kind: &'static str,
}

/// What stands on one line of the list, and how far down.
struct Entry {
    top: f32,
    height: f32,
    is: Is,
}

#[derive(Clone, Copy, PartialEq)]
enum Is {
    Heading(usize),
    Offer(usize),
}

#[derive(Clone, Copy)]
struct Columns {
    text: f32,
    word: f32,
    kind: f32,
    value: f32,
}

impl Columns {
    fn width(self) -> f32 {
        let gap = |room: f32| if room > 0.0 { room + GAP } else { 0.0 };
        self.text + gap(self.word) + gap(self.kind) + gap(self.value) + 2.0 * (INSET + MENU_FRAME)
    }
}

fn face() -> Face {
    Face::canvas(TEXT_SIZE as f32)
}

fn bold() -> Face {
    Face {
        font: VALUE_FONT,
        ..face()
    }
}

/// The widest of `texts`, by measuring only the longest few: a set may offer hundreds.
fn widest<'t>(texts: impl Iterator<Item = &'t str>, face: Face) -> f32 {
    let mut texts: Vec<&str> = texts.collect();
    texts.sort_by_key(|text| std::cmp::Reverse(text.len()));
    texts.dedup();
    let longest = texts.into_iter().take(ROWS);
    longest
        .map(|text| width_kept(text, face).ceil())
        .fold(0.0, f32::max)
}

/// The bytes of `text` that `typed` stands for: its start, or that of a later part of it.
fn typed_in(text: &str, typed: &str) -> Range<usize> {
    let starts = std::iter::once(0).chain(
        text.match_indices(['-', '_', '.'])
            .map(|(at, part)| at + part.len()),
    );
    let begins = |at: &usize| {
        text.get(*at..*at + typed.len())
            .is_some_and(|part| part.eq_ignore_ascii_case(typed))
    };
    starts
        .into_iter()
        .find(begins)
        .map_or(0..0, |at| at..at + typed.len())
}

impl Open {
    fn new<M>(line: &str, caret: usize, completion: Completion, offers: &dyn Offers<M>) -> Self {
        let typed = &line[completion.word..completion.replaces.end];
        let written = completion.sets.as_ref().and_then(|sets| offers.held(sets));
        let written = written.map_or_else(String::new, |held| held.name);
        let cells: Vec<Cells> = (completion.offers.iter())
            .map(|offer| {
                let text = offer.shown.clone();
                let (word, kind) = match &offer.kind {
                    OfferKind::Name(name, _) => (
                        if name.is_function() {
                            format!("{}: {}", name.form, name.word)
                        } else {
                            name.word.to_owned()
                        },
                        // In words where it hangs on what the name is given: the Info View's to say.
                        if name.gives.contains(' ') {
                            ""
                        } else {
                            name.gives
                        },
                    ),
                    OfferKind::Parameter { name, gives, .. } => (name.clone(), *gives),
                    OfferKind::Variable { gives, .. } => ("variable".to_owned(), *gives),
                    OfferKind::Surface => ("Surface".to_owned(), ""),
                    OfferKind::Value { label, .. } if *label != text => (label.clone(), "option"),
                    OfferKind::Value { .. } => (written.clone(), "option"),
                };
                Cells {
                    typed: typed_in(&text, typed),
                    text,
                    word,
                    kind,
                }
            })
            .collect();
        let values = completion.offers.iter().map(|offer| match &offer.kind {
            OfferKind::Name(_, Some(_)) | OfferKind::Value { .. } => VALUE_ROOM / 2.0,
            _ if offer.reference().is_some() => VALUE_ROOM,
            _ => 0.0,
        });
        let columns = Columns {
            text: widest(cells.iter().map(|c| c.text.as_str()), bold()).min(TEXT_ROOM),
            word: widest(cells.iter().map(|c| c.word.as_str()), face()).min(WORD_ROOM),
            kind: widest(cells.iter().map(|c| c.kind), face()),
            value: values.fold(0.0, f32::max),
        };
        let mut entries: Vec<Entry> = Vec::new();
        let mut add = |height: f32, is: Is| {
            let top = entries.last().map_or(0.0, |last| last.top + last.height);
            entries.push(Entry { top, height, is });
        };
        let mut group = None;
        for (index, offer) in completion.offers.iter().enumerate() {
            if offer.group != group {
                group = offer.group;
                if let Some(group) = group {
                    add(HEADING_HEIGHT, Is::Heading(group));
                }
            }
            add(MENU_ROW_HEIGHT, Is::Offer(index));
        }
        Self {
            line: line.to_owned(),
            caret,
            lit: completion.first,
            completion,
            cells,
            entries,
            columns,
            scroll: 0.0,
            fresh: true,
        }
    }

    /// The height of every entry.
    fn content(&self) -> f32 {
        (self.entries.last()).map_or(0.0, |last| last.top + last.height)
    }

    /// Of a list `height` tall, the room its entries have.
    fn view(&self, height: f32) -> f32 {
        let inner = height - 2.0 * MENU_FRAME;
        if self.content() > inner + 0.5 {
            inner - FOOT_HEIGHT
        } else {
            inner
        }
    }

    /// The size of the list, by a line with `above` and `below` it clear in a window `width` wide.
    fn size(&self, (above, below): (f32, f32), width: f32) -> Size {
        let most = ROWS as f32 * MENU_ROW_HEIGHT;
        let cut = |rows: f32| rows * MENU_ROW_HEIGHT + FOOT_HEIGHT + 2.0 * MENU_FRAME;
        let content = self.content();
        let whole = content + 2.0 * MENU_FRAME;
        let room = above.max(below);
        let height = if content <= most && whole <= room {
            whole
        } else {
            // As many whole rows as the larger side has room for, so the line typed stays in sight.
            let rows = (room - cut(0.0)) / MENU_ROW_HEIGHT;
            cut(rows.floor().clamp(1.0, ROWS as f32))
        };
        let bar = if content > most { BAR + 1.0 } else { 0.0 };
        Size::new((self.columns.width() + bar).min(width), height)
    }

    /// The top and the bottom of the lit row, with its group's heading where it is the first.
    fn lit_span(&self) -> (f32, f32) {
        let found = self
            .entries
            .iter()
            .position(|e| e.is == Is::Offer(self.lit));
        let Some(at) = found else {
            return (0.0, 0.0);
        };
        let row = &self.entries[at];
        let above = at.checked_sub(1).map(|above| &self.entries[above]);
        let top = match above {
            Some(heading) if matches!(heading.is, Is::Heading(_)) => heading.top,
            _ => row.top,
        };
        (top, row.top + row.height)
    }

    /// Scrolls as little as brings the lit row in sight.
    fn reveal(&mut self, view: f32) {
        let (top, bottom) = self.lit_span();
        self.scroll = self.scroll.clamp((bottom - view).min(top), top);
        self.hold(view);
    }

    fn hold(&mut self, view: f32) {
        self.scroll = self.scroll.clamp(0.0, (self.content() - view).max(0.0));
    }

    /// The offer under `at` in a list that lies at `bounds`.
    fn hit(&self, bounds: Rectangle, at: Point) -> Option<usize> {
        let y = at.y - bounds.y - MENU_FRAME;
        if !bounds.contains(at) || !(0.0..self.view(bounds.height)).contains(&y) {
            return None;
        }
        let y = y + self.scroll;
        self.entries.iter().find_map(|entry| match entry.is {
            Is::Offer(index) if (entry.top..entry.top + entry.height).contains(&y) => Some(index),
            _ => None,
        })
    }
}

impl State {
    pub(super) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub(super) fn close(&mut self) {
        self.moved |= self.open.take().is_some();
    }

    /// Follows the field, which holds `line` with its caret at the byte `caret`, or None where it has
    /// no keyboard or a selection. Only an edit opens the list: a caret moved into finished text doesn't.
    pub(super) fn follow<M>(
        &mut self,
        completing: &Completing<'_, M>,
        line: &str,
        caret: Option<usize>,
        edited: bool,
    ) {
        let Some(caret) = caret else {
            return self.close();
        };
        match &self.open {
            Some(open) if open.line == line && open.caret == caret => return,
            // Changed under the list, by an undo or another selection.
            Some(open) if !edited && open.line != line => return self.close(),
            _ => {}
        }
        let offers = &*completing.offers;
        let Some(completion) = offers.at(line, caret) else {
            return self.close();
        };
        if let Some(open) = &mut self.open
            && open.line == line
            && open.completion == completion
        {
            // The caret moved within the word.
            open.caret = caret;
            return;
        }
        self.open = Some(Open::new(line, caret, completion, offers));
        self.moved = true;
    }

    /// Tells who listens of the row now lit, if that changed.
    pub(super) fn tell<M>(&mut self, completing: &Completing<'_, M>, shell: &mut Shell<'_, M>) {
        if !std::mem::take(&mut self.moved) {
            return;
        }
        shell.request_redraw();
        let lit = (self.open.as_ref()).map(|open| (&*open.line, &open.completion, open.lit));
        if lit.is_none() && !self.told {
            return;
        }
        self.told = lit.is_some();
        let source = *self.source.get_or_insert_with(Source::new);
        shell.publish(completing.offers.lit(source, lit));
    }

    /// Tells who listens of the word at the caret, None without the keyboard, where that is news. An open list tells of
    /// its lit row, and as it closes the word is told again.
    pub(super) fn tell_word<M>(
        &mut self,
        completing: &Completing<'_, M>,
        at: Option<(&str, usize)>,
        shell: &mut Shell<'_, M>,
    ) {
        if self.is_open() {
            self.word = None;
            return;
        }
        let was = self.word.as_ref().map(|(line, caret)| (&**line, *caret));
        if was == at {
            return;
        }
        let source = *self.source.get_or_insert_with(Source::new);
        let said = match at {
            Some((line, caret)) => completing.offers.word(source, line, caret),
            None => Some(completing.offers.lit(source, None)),
        };
        self.word = at.map(|(line, caret)| (line.to_owned(), caret));
        if let Some(said) = said {
            shell.publish(said);
        }
    }

    fn light(&mut self, index: usize) {
        if let Some(open) = &mut self.open
            && open.lit != index
        {
            open.lit = index;
            self.moved = true;
        }
    }
}

/// What an offer is typed into: a field, or a page of text at the line its caret is on.
pub(super) trait Host<'a, M> {
    fn completing(&self) -> &Completing<'a, M>;
    /// The line typed in now; None without the keyboard.
    fn line(&self) -> Option<String>;
    /// Puts `line` in its place, with the caret at the byte `caret`, and tells the app if it is another.
    fn put(&mut self, line: &str, caret: usize, shell: &mut Shell<'_, M>);
}

impl State {
    /// Types the offer at `index` in place of the word, and looks at what comes next.
    fn take<M>(&mut self, index: usize, host: &mut dyn Host<'_, M>, shell: &mut Shell<'_, M>) {
        let Some(open) = &self.open else {
            return;
        };
        let Some((line, caret)) = open.completion.take(&open.line, index) else {
            return;
        };
        host.put(&line, caret, shell);
        self.ahead = true;
        self.close();
        self.follow(host.completing(), &line, Some(caret), true);
        // What was taken is a name whole: a longer one is there to type, not to offer.
        if let Some(open) = &self.open
            && open.completion.is_typed(&line, open.lit)
        {
            self.close();
        }
    }

    /// Whether the field's input is still to be given a row that went in; asked once.
    pub(super) fn take_ahead(&mut self) -> bool {
        std::mem::take(&mut self.ahead)
    }

    /// Answers a key press; whether the list took it, and so keeps it from the app.
    pub(super) fn press<M>(
        &mut self,
        (key, modifiers): (&Key, keyboard::Modifiers),
        host: &mut dyn Host<'_, M>,
        shell: &mut Shell<'_, M>,
    ) -> bool {
        let chord = modifiers.control() || modifiers.alt() || modifiers.logo();
        if chord || !self.key(key, modifiers, host, shell) {
            return false;
        }
        super::picker::keep_key(key);
        shell.capture_event();
        if let Some(open) = &mut self.open {
            open.fresh = true;
        }
        true
    }

    fn key<M>(
        &mut self,
        key: &Key,
        modifiers: keyboard::Modifiers,
        host: &mut dyn Host<'_, M>,
        shell: &mut Shell<'_, M>,
    ) -> bool {
        let Some(open) = &self.open else {
            return false;
        };
        let lit = open.lit;
        match key.as_ref() {
            Key::Named(Named::Escape) => self.close(),
            // To the field: a line more, or a commit.
            Key::Named(Named::Enter | Named::Tab) if modifiers.shift() => {
                self.close();
                return false;
            }
            // Finished already, or a name that two Surfaces have: the commit says what is wrong.
            Key::Named(Named::Enter)
                if open.completion.is_typed(&open.line, lit)
                    || !open.completion.offers[lit].available =>
            {
                self.close();
                return false;
            }
            Key::Named(Named::Enter | Named::Tab) => self.take(lit, host, shell),
            Key::Named(named @ (Named::ArrowUp | Named::ArrowDown)) if !modifiers.shift() => {
                let offers = open.completion.offers.len();
                if let Some(next) = step(offers, Some(lit), named == Named::ArrowDown) {
                    self.light(next);
                }
            }
            _ => return false,
        }
        true
    }
}

/// The open list over the window, if `state` has one for the line `host` holds. `place` says where in the window
/// the word being typed starts, as tall as its line: it is given the list's line, and the bytes of it that the
/// word and the caret stand at.
pub(super) fn overlay<'b, 'a: 'b, M: 'b>(
    state: &'b mut State,
    host: impl Host<'a, M> + 'b,
    place: impl FnOnce(&str, usize, usize) -> Option<Rectangle>,
) -> Option<overlay::Element<'b, M, iced::Theme, Renderer>> {
    let open = state.open.as_ref()?;
    if host.line()? != open.line {
        return None;
    }
    let word = place(&open.line, open.completion.word, open.caret)?;
    Some(overlay::Element::new(Box::new(List {
        state,
        host: Box::new(host),
        word,
        passed: false,
    })))
}

struct List<'b, 'a, M> {
    state: &'b mut State,
    host: Box<dyn Host<'a, M> + 'b>,
    /// The start of the word being typed, as tall as the field.
    word: Rectangle,
    /// Whether a key of this frame went to the field. iced gives the list every event of a frame before
    /// the field has the first, so the keys after that one are the field's to hand on, in their order.
    passed: bool,
}

impl<M> overlay::Overlay<M, iced::Theme, Renderer> for List<'_, '_, M> {
    fn layout(&mut self, _: &Renderer, window: Size) -> layout::Node {
        let Some(open) = &mut self.state.open else {
            return layout::Node::new(Size::ZERO);
        };
        let above = self.word.y - CLEAR;
        let below = window.height - self.word.y - self.word.height - CLEAR;
        let size = open.size((above, below), window.width);
        open.reveal_once(size.height);
        let at = Anchor::below(self.word, CLEAR).place(size, window);
        layout::Node::new(size).move_to(at)
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
    ) {
        if let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event {
            if !self.passed {
                let host = &mut *self.host;
                self.passed = !self.state.press((key, *modifiers), host, shell);
                self.state.tell(self.host.completing(), shell);
            }
            return;
        }
        // Closed by an earlier event of the same batch: the rest are the window's.
        let Some(open) = &mut self.state.open else {
            return;
        };
        let bounds = layout.bounds();
        let view = open.view(bounds.height);
        let over = cursor.position_over(bounds);
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(_))
            | Event::Touch(touch::Event::FingerPressed { .. }) => match over {
                Some(at) => {
                    // A press on a heading, the foot or a row that can't be typed does nothing.
                    if let Some(index) = open.hit(bounds, at) {
                        self.state.take(index, &mut *self.host, shell);
                    }
                    shell.capture_event();
                }
                None => self.state.close(),
            },
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                if let Some(index) = over.and_then(|at| open.hit(bounds, at)) {
                    self.state.light(index);
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) if over.is_some() => {
                open.scroll -= match delta {
                    mouse::ScrollDelta::Lines { y, .. } => y * MENU_ROW_HEIGHT,
                    mouse::ScrollDelta::Pixels { y, .. } => *y,
                };
                open.hold(view);
                shell.capture_event();
                shell.request_redraw();
            }
            _ => {}
        }
        self.state.tell(self.host.completing(), shell);
    }

    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
    ) -> mouse::Interaction {
        let bounds = layout.bounds();
        match (cursor.position_over(bounds), &self.state.open) {
            (Some(at), Some(open)) => match open.hit(bounds, at) {
                Some(index) if open.completion.offers[index].available => {
                    mouse::Interaction::Pointer
                }
                _ => mouse::Interaction::Idle,
            },
            _ => mouse::Interaction::None,
        }
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        _: &iced::Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
    ) {
        if let Some(open) = &self.state.open {
            renderer.with_layer(layout.bounds(), |renderer| {
                open.draw(renderer, layout.bounds(), self.host.completing());
            });
        }
    }
}

/// One text of a row, its line centred on `at`.
struct Ink {
    at: Point,
    align: text::Alignment,
    face: Face,
    color: Color,
}

fn write(renderer: &mut Renderer, content: String, ink: Ink, clip: Rectangle) {
    renderer.fill_text(
        text::Text {
            content,
            // Never without an end: the renderer then draws the first letter alone.
            bounds: clip.size(),
            size: ink.face.size,
            line_height: text::LineHeight::default(),
            font: ink.face.font,
            align_x: ink.align,
            align_y: alignment::Vertical::Center,
            shaping: ink.face.shaping,
            wrapping: Wrapping::None,
        },
        ink.at,
        ink.color,
        clip,
    );
}

fn fill(renderer: &mut Renderer, bounds: Rectangle, color: Color) {
    renderer.fill_quad(
        renderer::Quad {
            bounds,
            ..Default::default()
        },
        color,
    );
}

impl Open {
    /// As a list just opened or narrowed is laid out: its lit row in sight.
    fn reveal_once(&mut self, height: f32) {
        let view = self.view(height);
        if std::mem::take(&mut self.fresh) {
            self.reveal(view);
        }
        self.hold(view);
    }

    fn draw<M>(&self, renderer: &mut Renderer, bounds: Rectangle, completing: &Completing<'_, M>) {
        let theme = &completing.theme;
        let style = menu::panel_style(theme);
        if let Some(background) = style.background {
            let quad = renderer::Quad {
                bounds,
                border: style.border,
                ..Default::default()
            };
            renderer.fill_quad(quad, background);
        }
        let inner = bounds.shrink(theme.pixels.line(MENU_FRAME));
        let shown = Rectangle {
            height: self.view(bounds.height).min(inner.height),
            ..inner
        };
        let more = self.content() > shown.height + 0.5;
        renderer.with_layer(shown, |renderer| {
            for entry in &self.entries {
                let row = Rectangle {
                    y: shown.y + entry.top - self.scroll,
                    height: entry.height,
                    ..shown
                };
                if row.y + row.height <= shown.y || row.y >= shown.y + shown.height {
                    continue;
                }
                match entry.is {
                    Is::Heading(group) => self.draw_heading(renderer, row, group, theme),
                    Is::Offer(index) => self.draw_offer(renderer, row, index, completing, more),
                }
            }
            if more {
                let share = shown.height / self.content();
                let bar = Rectangle {
                    x: shown.x + shown.width - BAR,
                    y: shown.y + self.scroll * share,
                    width: BAR,
                    height: shown.height * share,
                };
                fill(renderer, bar, theme.text_disabled);
            }
        });
        if more {
            self.draw_foot(renderer, inner, shown, theme);
        }
    }

    fn draw_heading(&self, renderer: &mut Renderer, row: Rectangle, group: usize, theme: &Theme) {
        if group_is_later(&self.entries, group) {
            let line = Rectangle { height: 1.0, ..row };
            fill(renderer, line, theme.rule_ink(Level::Light));
        }
        let name = self.completion.groups.get(group);
        let face = Face::canvas(crate::style::detail::HEADING_TEXT_SIZE as f32);
        let ink = Ink {
            at: Point::new(row.x + INSET, row.center_y()),
            align: text::Alignment::Left,
            face,
            color: theme.label_ink,
        };
        let room = row.width - 2.0 * INSET;
        let name = name.map_or_else(String::new, |name| fit_ellipsis_kept(name, room, face));
        write(renderer, name, ink, row);
    }

    fn draw_offer<M>(
        &self,
        renderer: &mut Renderer,
        row: Rectangle,
        index: usize,
        completing: &Completing<'_, M>,
        more: bool,
    ) {
        let theme = &completing.theme;
        let (offer, cells) = (&self.completion.offers[index], &self.cells[index]);
        if index == self.lit {
            fill(renderer, row, theme.surface_highlight);
        }
        let ink = menu::ink(theme, !offer.available);
        let dim = theme.label_ink;
        let bar = if more { BAR + 1.0 } else { 0.0 };
        let right = row.x + row.width - INSET - bar;
        let mut put = |content: String, x: f32, face: Face, color: Color, align| {
            // Every column on the baseline of the plain text, by whole points: a part of a pixel left over
            // moves the glyphs of one column and not another's.
            let lower = (baseline(self::face()) - baseline(face)).round();
            let y = row.center_y() + lower;
            let at = Point::new(x, y);
            let ink = Ink {
                at,
                align,
                face,
                color,
            };
            write(renderer, content, ink, row);
        };
        let left = text::Alignment::Left;
        let mut x = row.x + INSET;
        let weight = if offer.available { bold() } else { face() };
        if width_kept(&cells.text, weight) <= self.columns.text + 1.0 {
            // The letters typed stand out from the rest of the name.
            let Range { start, end } = cells.typed;
            let lit = if offer.available {
                theme.match_ink
            } else {
                ink
            };
            for (piece, color) in [
                (0..start, ink),
                (start..end, lit),
                (end..cells.text.len(), ink),
            ] {
                if !piece.is_empty() {
                    let from = width_kept(&cells.text[..piece.start], weight);
                    put(cells.text[piece].to_owned(), x + from, weight, color, left);
                }
            }
        } else {
            let text = fit_ellipsis_kept(&cells.text, self.columns.text, weight);
            put(text, x, weight, ink, left);
        }
        x += self.columns.text + GAP;
        // A window too narrow for the list takes it from the words.
        let others = [self.columns.kind, self.columns.value];
        let others: f32 = (others.iter().filter(|room| **room > 0.0))
            .map(|w| w + GAP)
            .sum();
        let room = self.columns.word.min(right - x - others).max(0.0);
        if room > 0.0 {
            let word = fit_ellipsis_kept(&cells.word, room, face());
            put(word, x, face(), ink, left);
            x += room + GAP;
        }
        if !cells.kind.is_empty() {
            put(cells.kind.to_owned(), x, face(), dim, left);
        }
        let align = text::Alignment::Right;
        match &offer.kind {
            OfferKind::Name(_, Some(count)) => put(format!("{count} ▸"), right, face(), dim, align),
            OfferKind::Value { number, .. } => {
                let sets = self.completion.sets.as_ref();
                let held = sets.and_then(|sets| completing.offers.held(sets));
                if held.is_some_and(|held| held.number == *number) {
                    put("now".to_owned(), right, face(), dim, align);
                }
            }
            _ => {
                let held = offer.reference().and_then(|r| completing.offers.held(r));
                if let Some(value) = held.and_then(|held| held.value) {
                    let value = fit_ellipsis_kept(&value, self.columns.value, face());
                    put(value, right, face(), ink, align);
                }
            }
        }
    }

    /// How many are in sight, and the keys.
    fn draw_foot(
        &self,
        renderer: &mut Renderer,
        inner: Rectangle,
        shown: Rectangle,
        theme: &Theme,
    ) {
        let foot = Rectangle {
            y: shown.y + shown.height,
            height: inner.height - shown.height,
            ..inner
        };
        let line = Rectangle {
            height: 1.0,
            ..foot
        };
        fill(renderer, line, theme.rule_ink(Level::Light));
        let rows = |entry: &&Entry| matches!(entry.is, Is::Offer(_));
        let whole = |entry: &&Entry| {
            entry.top >= self.scroll - 0.5
                && entry.top + entry.height <= self.scroll + shown.height + 0.5
        };
        let seen = self.entries.iter().filter(rows).filter(whole).count();
        let face = Face {
            size: Pixels(NOTE_TEXT_SIZE as f32),
            ..face()
        };
        let y = foot.center_y();
        let texts = [
            (
                format!("{seen} of {}", self.completion.offers.len()),
                foot.x + INSET,
                text::Alignment::Left,
            ),
            (
                FOOT.to_owned(),
                foot.x + foot.width - INSET,
                text::Alignment::Right,
            ),
        ];
        for (content, x, align) in texts {
            let ink = Ink {
                at: Point::new(x, y),
                align,
                face,
                color: theme.label_ink,
            };
            write(renderer, content, ink, foot);
        }
    }
}

/// Whether `group`'s heading stands below another group.
fn group_is_later(entries: &[Entry], group: usize) -> bool {
    entries.first().is_some_and(|e| e.is != Is::Heading(group))
}
