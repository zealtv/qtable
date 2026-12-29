//! The path field: an editable OSC path set after the dim part it inherits, so the line
//! reads as the address that gets sent. Three small parts sit in one frame: the inherited prefix (`PrefixText`),
//! the borderless input, and an optional Absolute toggle. `PathFrame` draws the frame.
use super::widgets::Looks;
use super::{ControlKind, Interaction, Look, SizeRole, State, Theme, kinds};
use crate::style::VALUE_FONT;
use iced::advanced::text::{self, Paragraph as _};
use iced::advanced::widget::{Operation, Tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, overlay, renderer};
use iced::{Color, Element, Event, Length, Padding, Pixels, Rectangle, Renderer, Size, mouse};

/// Minimum editable width, including padding and room for the cursor.
pub(crate) const CURSOR_FLOOR: f32 = 12.0;

/// A path field: names a piece of an OSC address and shows what it inherits.
pub(crate) struct PathField<S> {
    /// Shown when the field is empty: "no path", "/path".
    pub placeholder: &'static str,
    /// The inherited part; empty when absolute or when nothing is inherited.
    pub prefix: Prefix,
    /// `None`: this field offers no Absolute toggle.
    pub absolute: Option<bool>,
    /// What the field reports while the pointer rests on it; the panel chooses the type.
    pub subject: S,
    /// A path too long for the field shows its end while nobody types in it, instead of its start: for a
    /// field too narrow for most paths.
    pub end_when_idle: bool,
    /// A piece of the path to flash, as a pad does, while nobody types in the field: one the app has just
    /// written there. Its last place counts.
    pub flash: Option<String>,
}

impl<S> PathField<S> {
    pub(crate) fn input_placeholder(&self) -> &'static str {
        if self.prefix.text().is_empty() {
            self.placeholder
        } else {
            ""
        }
    }
}

impl<S> ControlKind for PathField<S> {
    fn look(&self, theme: &Theme, state: State, interaction: Interaction) -> Look {
        kinds::field_look(theme, state, interaction)
    }

    fn role(&self) -> SizeRole {
        SizeRole::Fill
    }
}

/// Presentation ownership, independent of the model that supplies a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ownership {
    Inherited,
    Parent,
    Own,
}

impl Ownership {
    pub(crate) fn ink(self, theme: &Theme, enabled: bool) -> Color {
        if !enabled {
            return theme.text_disabled;
        }
        match self {
            Self::Inherited => theme.text_disabled,
            Self::Parent => theme.path_parent,
            Self::Own => theme.control_foreground,
        }
    }
}

/// A labelled piece; the label is used by the Info View, never interpreted by the field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Segment {
    pub label: &'static str,
    pub path: String,
    pub ownership: Ownership,
    /// The widest `path` can read, where a live value stands in it: what a line leaves room for.
    pub widest: Option<String>,
}

impl Segment {
    pub(crate) fn new(label: &'static str, path: impl Into<String>, ownership: Ownership) -> Self {
        Self {
            label,
            path: path.into(),
            ownership,
            widest: None,
        }
    }

    /// As it reads at its widest.
    pub(crate) fn widest(&self) -> &str {
        self.widest.as_deref().unwrap_or(&self.path)
    }
}

/// The first destination's ordered prefix pieces, and the count of other distinct paths.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Prefix {
    pub segments: Vec<Segment>,
    pub more: usize,
}

impl Prefix {
    pub(crate) fn text(&self) -> String {
        self.segments.iter().map(|s| s.path.as_str()).collect()
    }
}

/// The border and fill the frame draws: the pressed (orange) look while the input has
/// focus, otherwise idle. A rejected draft is already in both looks, so it wins over focus.
pub(crate) fn frame_look(looks: &Looks, focused: bool) -> Look {
    if focused { looks.pressed } else { looks.idle }
}

/// Drop whole leading segments for an ellipsis until `full` fits `budget`:
/// `/bop/drums/kick` → `.../drums/kick` → `.../kick` → `...`.
pub(crate) fn shorten(full: &str, budget: f32, width: impl Fn(&str) -> f32) -> String {
    if full.is_empty() || width(full) <= budget {
        return full.to_owned();
    }
    for (start, _) in full.match_indices('/').skip(1) {
        let shown = format!("...{}", &full[start..]);
        if width(&shown) <= budget {
            return shown;
        }
    }
    "...".to_owned()
}

/// What a field too narrow for `full` shows while nobody types in it: the end, which tells one path from
/// another, by whole segments where one fits.
fn idle_end(full: &str, budget: f32, width: impl Fn(&str) -> f32) -> String {
    let shown = shorten(full, budget, &width);
    if shown != "..." {
        return shown;
    }
    let ends = full
        .char_indices()
        .map(|(at, _)| format!("...{}", &full[at..]));
    let mut ends = ends.skip(1);
    ends.find(|end| width(end) <= budget).unwrap_or(shown)
}

pub(super) type Para = <Renderer as text::Renderer>::Paragraph;

pub(super) fn paragraph(content: &str, size: Pixels, bounds: Size) -> Para {
    #[cfg(test)]
    super::measure::shaped::add();
    Para::with_text(text::Text {
        content,
        bounds,
        size,
        line_height: text::LineHeight::default(),
        font: VALUE_FONT,
        align_x: text::Alignment::Default,
        align_y: iced::alignment::Vertical::Center,
        shaping: text::Shaping::Basic,
        wrapping: text::Wrapping::None,
    })
}

/// Text width in the value font (`control::measure`, the one place text is measured).
pub(crate) fn measure(content: &str, size: Pixels) -> f32 {
    super::measure::width(content, super::measure::Face::value(size))
}

/// `measure`, remembered: for a line that is laid out on every frame and seldom reads otherwise.
pub(crate) fn measure_kept(content: &str, size: Pixels) -> f32 {
    super::measure::width_kept(content, super::measure::Face::value(size))
}

/// The dim inherited part. It shortens itself from the left to fit the space left by the typed text and controls.
/// The editable part always keeps room for its cursor. It takes no cursor, selection or copy.
pub(crate) struct PrefixText {
    segments: Vec<Segment>,
    reserved: f32,
    size: Pixels,
    theme: Theme,
    enabled: bool,
    shown: Vec<(Para, Color)>,
}

impl PrefixText {
    pub(crate) fn new(
        segments: Vec<Segment>,
        reserved: f32,
        size: u32,
        theme: Theme,
        enabled: bool,
    ) -> Self {
        Self {
            segments,
            reserved,
            size: Pixels(size as f32),
            theme,
            enabled,
            shown: Vec::new(),
        }
    }

    fn shown_spans(&self, budget: f32) -> Vec<(String, Ownership)> {
        shown_spans(&self.segments, budget, self.size)
    }
}

/// The segments as they fit `budget`, each in its ownership: whole leading segments give way to
/// a dim `...` (`shorten`), so the nearest pieces stay readable. Shared by the path field's
/// prefix and the path read-out.
pub(crate) fn shown_spans(
    segments: &[Segment],
    budget: f32,
    size: Pixels,
) -> Vec<(String, Ownership)> {
    let full: String = segments.iter().map(|s| s.path.as_str()).collect();
    let omitted = omitted(&full, budget, size);
    spans_from(segments, omitted)
}

/// `shown_spans` where values in the segments change: what gives way is decided by the segments at their
/// widest, so it stays the same whatever they read now. With it, the room they take then.
pub(crate) fn steady_spans(
    segments: &[Segment],
    budget: f32,
    size: Pixels,
) -> (Vec<(String, Ownership)>, f32) {
    let width = |spans: &[(String, Ownership)]| -> f32 {
        spans.iter().map(|(s, _)| measure_kept(s, size)).sum()
    };
    if segments.iter().all(|s| s.widest.is_none()) {
        let spans = shown_spans(segments, budget, size);
        let width = width(&spans);
        return (spans, width);
    }
    let widest: Vec<Segment> = segments
        .iter()
        .map(|s| Segment::new(s.label, s.widest(), s.ownership))
        .collect();
    let full: String = widest.iter().map(|s| s.path.as_str()).collect();
    let cut = omitted(&full, budget, size);
    // The same part of the path as it reads now: a value holds no slash, so the slashes are as many.
    let now: String = segments.iter().map(|s| s.path.as_str()).collect();
    let at = if cut == 0 {
        0
    } else {
        let gone = full[..cut].matches('/').count();
        let starts = now.match_indices('/').nth(gone);
        starts.map_or(now.len(), |(at, _)| at)
    };
    let spans = spans_from(segments, at);
    let room = width(&spans_from(&widest, cut)).max(width(&spans));
    (spans, room)
}

/// How much of the front of `full` gives way in `budget`.
fn omitted(full: &str, budget: f32, size: Pixels) -> usize {
    let shown = shorten(full, budget, |s| measure_kept(s, size));
    if shown == full {
        0
    } else {
        full.len() - (shown.len() - 3)
    }
}

/// The segments without their first `omitted` bytes, behind `...` where there are any.
fn spans_from(segments: &[Segment], omitted: usize) -> Vec<(String, Ownership)> {
    let mut spans = Vec::new();
    if omitted > 0 {
        spans.push(("...".to_owned(), Ownership::Inherited));
    }
    let mut offset = 0;
    for segment in segments {
        let start = omitted.saturating_sub(offset).min(segment.path.len());
        if start < segment.path.len() {
            spans.push((segment.path[start..].to_owned(), segment.ownership));
        }
        offset += segment.path.len();
    }
    spans
}

impl<M> Widget<M, iced::Theme, Renderer> for PrefixText {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let budget = (limits.max().width - self.reserved).max(0.0);
        self.shown = self
            .shown_spans(budget)
            .into_iter()
            .map(|(text, ownership)| {
                (
                    paragraph(&text, self.size, Size::INFINITE),
                    ownership.ink(&self.theme, self.enabled),
                )
            })
            .collect();
        let width: f32 = self.shown.iter().map(|(p, _)| p.min_bounds().width).sum();
        let height = self
            .shown
            .iter()
            .map(|(p, _)| p.min_bounds().height)
            .fold(0.0, f32::max);
        layout::Node::new(Size::new(width.ceil(), height.ceil()))
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        _: &iced::Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::text::Renderer as _;
        let bounds = layout.bounds();
        let mut x = bounds.x;
        for (paragraph, colour) in &self.shown {
            let anchor = Rectangle { x, ..bounds }.anchor(
                paragraph.min_bounds(),
                paragraph.align_x(),
                iced::alignment::Vertical::Center,
            );
            renderer.fill_paragraph(paragraph, anchor, *colour, *viewport);
            x += paragraph.min_bounds().width;
        }
    }
}

impl<'a, M: 'a> From<PrefixText> for Element<'a, M> {
    fn from(widget: PrefixText) -> Self {
        Element::new(widget)
    }
}

/// A piece of the path to flash, the path it is in and their text size.
pub(crate) struct Flash {
    pub value: String,
    pub piece: String,
    pub size: Pixels,
}

/// The frame around the row of parts: the field's fill and 1 px border, orange while the
/// input inside has focus and red while its draft is rejected. A press on the dim parts or
/// the padding asks for focus (`on_focus`) instead of dropping it.
pub(crate) struct PathFrame<'a, M> {
    content: Element<'a, M>,
    looks: Looks,
    width: Length,
    height: f32,
    on_focus: Option<M>,
    /// Its last part, a switch or an arrow, takes its own presses.
    ends: bool,
    /// The path and its text size, for a field that shows a long one's end while idle.
    idle_end: Option<(String, Pixels)>,
    flash: Option<Flash>,
}

impl<'a, M> PathFrame<'a, M> {
    pub(crate) fn new(
        content: impl Into<Element<'a, M>>,
        looks: Looks,
        width: Length,
        height: f32,
        on_focus: Option<M>,
        ends: bool,
        idle_end: Option<(String, Pixels)>,
    ) -> Self {
        Self {
            content: content.into(),
            looks,
            width,
            height,
            on_focus,
            ends,
            idle_end,
            flash: None,
        }
    }

    /// The end of a path too long for the input at `input`, over the input's own text, which would show
    /// the start. The caret brings the whole path back.
    fn draw_idle_end(&self, renderer: &mut Renderer, input: Rectangle, viewport: &Rectangle) {
        use iced::advanced::Renderer as _;
        let Some((value, size)) = &self.idle_end else {
            return;
        };
        let room = input.width - INPUT_RIGHT;
        if measure(value, *size) <= room {
            return;
        }
        let Some(seen) = input.intersection(viewport) else {
            return;
        };
        let shown = idle_end(value, room, |s| measure(s, *size));
        renderer.with_layer(seen, |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: input,
                    ..Default::default()
                },
                self.looks.idle.fill,
            );
            write(renderer, shown, *size, input, self.looks.idle.ink, seen);
        });
    }

    pub(crate) fn flash(mut self, flash: Option<Flash>) -> Self {
        self.flash = flash;
        self
    }

    /// The piece that flashes, on the ground of a pad that was just hit, over the same words at rest.
    fn draw_flash(&self, renderer: &mut Renderer, input: Rectangle, viewport: &Rectangle) {
        use iced::advanced::Renderer as _;
        let Some(Flash { value, piece, size }) = &self.flash else {
            return;
        };
        let width = |words: &str| measure(words, *size);
        let shown = match &self.idle_end {
            Some(_) => idle_end(value, input.width - INPUT_RIGHT, width),
            None => value.clone(),
        };
        // A piece longer than the field is all that shows of the path.
        let (before, piece) = match shown.rfind(piece.as_str()) {
            Some(at) => (width(&shown[..at]), piece.clone()),
            None => (0.0, shown),
        };
        let place = Rectangle {
            x: input.x + before,
            width: width(&piece),
            ..input
        };
        let Some(seen) = input.intersection(viewport) else {
            return;
        };
        let theme = &self.looks.theme;
        renderer.with_layer(seen, |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: place,
                    ..Default::default()
                },
                theme.pad_hit,
            );
            write(renderer, piece, *size, place, theme.pad_hit_ink, seen);
        });
    }
}

/// `words` where the input would write them in `place`.
fn write(
    renderer: &mut Renderer,
    words: String,
    size: Pixels,
    place: Rectangle,
    ink: Color,
    seen: Rectangle,
) {
    use iced::advanced::text::Renderer as _;
    let text = text::Text {
        content: words,
        bounds: Size::new(f32::INFINITY, place.height),
        size,
        line_height: text::LineHeight::default(),
        font: VALUE_FONT,
        align_x: text::Alignment::Default,
        align_y: iced::alignment::Vertical::Center,
        shaping: text::Shaping::Basic,
        wrapping: text::Wrapping::None,
    };
    let at = iced::Point::new(place.x, place.center_y());
    renderer.fill_text(text, at, ink, seen);
}

// Controls::path builds the row as [leading padding, prefix, text_input, +N?,
// divider?, Absolute?, arrow?]. Keep this index aligned with that order: draw downcasts
// this child's state to text_input::State, and update uses its bounds for presses.
const INPUT_PART: usize = 2;

const BORDER: f32 = 1.0;
/// Kept clear at the input's right.
const INPUT_RIGHT: f32 = 4.0;

impl<M: Clone> Widget<M, iced::Theme, Renderer> for PathFrame<'_, M> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(self.width, Length::Fixed(self.height))
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::padded(
            limits,
            self.width,
            Length::Fixed(self.height),
            Padding::new(self.looks.theme.pixels.line(BORDER)),
            |limits| {
                self.content
                    .as_widget_mut()
                    .layout(&mut tree.children[0], renderer, limits)
            },
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content.as_widget_mut().operate(
            &mut tree.children[0],
            layout.children().next().expect("frame content"),
            renderer,
            operation,
        );
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let inner = layout.children().next().expect("frame content");
        // Swallow inherited-part presses before the input can treat them as blur.
        let parts: Vec<_> = inner.children().collect();
        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event
            && let Some(on_focus) = &self.on_focus
            && let Some(p) = cursor
                .position_over(layout.bounds())
                .filter(|p| viewport.contains(*p))
            && !parts[INPUT_PART].bounds().contains(p)
            && !(self.ends && parts.last().expect("a last part").bounds().contains(p))
        {
            shell.publish(on_focus.clone());
            shell.capture_event();
            return;
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            inner,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout.children().next().expect("frame content"),
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        // Read the input state at draw time: focus operations can run without an update.
        let focused = tree.children[0].children[INPUT_PART]
            .state
            .downcast_ref::<iced::widget::text_input::State<Para>>()
            .is_focused();
        let look = frame_look(&self.looks, focused);
        let frame = renderer::Quad {
            bounds: layout.bounds(),
            border: self.looks.field_border(look.frame),
            ..Default::default()
        };
        renderer.fill_quad(frame, look.fill);
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout.children().next().expect("frame content"),
            cursor,
            viewport,
        );
        // The parts leave room for a frame of one point, and the switch has a ground of its own.
        if self.looks.refused() {
            renderer.fill_quad(frame, Color::TRANSPARENT);
        }
        if !focused {
            let content = layout.children().next().expect("frame content");
            let input = content.children().nth(INPUT_PART).expect("input");
            self.draw_idle_end(renderer, input.bounds(), viewport);
            self.draw_flash(renderer, input.bounds(), viewport);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: iced::Vector,
    ) -> Option<overlay::Element<'b, M, iced::Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout.children().next().expect("frame content"),
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, M: Clone + 'a> From<PathFrame<'a, M>> for Element<'a, M> {
    fn from(frame: PathFrame<'a, M>) -> Self {
        Element::new(frame)
    }
}

#[cfg(test)]
mod tests;
