//! A thin white outline follows the last control clicked in this window, like Live's focus border.
//! GUI session state only: it never dispatches project edits or OSC.
use crate::control::pixels::Pixels;
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, overlay, renderer, widget};
use iced::{Color, Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector, mouse};
use qtable_engine::model::{SceneId, TrackId};
use std::any::Any;
use std::fmt::Debug;
use std::hash::Hash;
use widget::{Operation, Tree, tree};

mod region;
pub(crate) use region::region;

/// Where a control lives, so the same model field shown twice stays two focus targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum View {
    ControlBar,
    StatusBar,
    Mixer,
    Main,
    Track,
    Output,
    Grid,
    Clip,
    Scene,
    /// The mapping list of Map Mode.
    Mappings,
    /// The left column's Mod tab.
    Modulation,
    /// The Settings pane.
    Settings,
    /// The Browser (the Receivers section's address field).
    Browser,
}

/// Whose control it is, after the Live Object Model's Song, Track, Scene and ClipSlot.
/// Groups and outputs are tracks reached through `TrackId`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum ControlOwner {
    Song,
    Device(qtable_engine::model::DeviceId),
    Track(TrackId),
    Scene(SceneId),
    /// A slot by its track (or group) and row; a clip's fields belong to its slot.
    ClipSlot(TrackId, usize),
    /// A MIDI input port, by a hash of its name.
    Port(u64),
}

/// The model field a text control edits, as the app names it. The control layer only stores,
/// compares and hands the key back; the key is its own owner, and it names its text input.
pub(crate) trait ControlKey: Copy + Eq + Hash + Debug + Send + 'static {
    /// The app's help ids, which every control built over this key carries (`control::help`).
    type Help: crate::control::help::HelpId;

    fn input_id(self) -> iced::widget::Id;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Target<Key> {
    Field(Key),
    FieldAction(Key, &'static str),
    Action(ControlOwner, &'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct ControlId<Key> {
    view: View,
    target: Target<Key>,
}

impl<Key: ControlKey> ControlId<Key> {
    /// A text field, by the model field it edits and the view that shows it.
    pub(crate) fn field(view: View, key: Key) -> Self {
        Self {
            view,
            target: Target::Field(key),
        }
    }

    /// A picker or button attached to a field, distinct from its value input.
    pub(crate) fn field_action(view: View, key: Key, name: &'static str) -> Self {
        Self {
            view,
            target: Target::FieldAction(key, name),
        }
    }

    /// The view the control sits in.
    pub(crate) fn view(self) -> View {
        self.view
    }

    /// The model field a text control edits, for its iced widget id.
    pub(crate) fn field_key(self) -> Option<Key> {
        match self.target {
            Target::Field(key) => Some(key),
            Target::Action(..) | Target::FieldAction(..) => None,
        }
    }

    /// The model field behind the control: the one it edits, or the one it is attached to.
    pub(crate) fn of_field(self) -> Option<Key> {
        match self.target {
            Target::Field(key) | Target::FieldAction(key, _) => Some(key),
            Target::Action(..) => None,
        }
    }

    /// The field that the control `name` is attached to, if this is that control.
    pub(crate) fn action_on(self, name: &'static str) -> Option<Key> {
        match self.target {
            Target::FieldAction(key, of) if of == name => Some(key),
            _ => None,
        }
    }

    /// The name of a control that has an owner and no field.
    pub(crate) fn action_name(self) -> Option<&'static str> {
        match self.target {
            Target::Action(_, name) => Some(name),
            _ => None,
        }
    }

    /// A button or picker, by a stable action name and its owner.
    pub(crate) fn action(view: View, name: &'static str, owner: ControlOwner) -> Self {
        Self {
            view,
            target: Target::Action(owner, name),
        }
    }
}

/// The last clicked control of one window.
#[derive(Debug)]
pub(crate) struct ControlFocus<Key> {
    current: Option<ControlId<Key>>,
}

impl<Key> Default for ControlFocus<Key> {
    fn default() -> Self {
        Self { current: None }
    }
}

impl<Key: ControlKey> ControlFocus<Key> {
    pub(crate) fn claim(&mut self, id: ControlId<Key>) {
        self.current = Some(id);
    }

    /// Nothing is selected, as on the grid or while Tab is between two fields.
    pub(crate) fn clear(&mut self) {
        self.current = None;
    }

    pub(crate) fn has(&self, id: ControlId<Key>) -> bool {
        self.current == Some(id)
    }

    /// The track owning the focused action control of this name and view, if that is the focus.
    pub(crate) fn track_action(&self, view: View, name: &'static str) -> Option<TrackId> {
        match self.current? {
            ControlId {
                view: v,
                target: Target::Action(ControlOwner::Track(track), n),
            } if v == view && n == name => Some(track),
            _ => None,
        }
    }

    /// The focused control, for canvases that draw their own outline.
    pub(crate) fn current(&self) -> Option<ControlId<Key>> {
        self.current
    }

    /// Wraps controls so the focused one wears its outline in `theme`.
    pub(crate) fn outlines(&self, theme: crate::control::Theme) -> Outlines<'_, Key> {
        Outlines { focus: self, theme }
    }
}

/// The focus with the theme its outline is drawn in.
pub(crate) struct Outlines<'f, Key> {
    focus: &'f ControlFocus<Key>,
    theme: crate::control::Theme,
}

impl<Key: ControlKey> Outlines<'_, Key> {
    /// Wrap a finished control. A disabled control never claims focus, and a validation
    /// border (`invalid`) stays the stronger signal, so the outline is not drawn over it.
    pub(crate) fn wrap<'a, M: 'a>(
        &self,
        id: ControlId<Key>,
        enabled: bool,
        invalid: bool,
        content: impl Into<Element<'a, M>>,
        on_claim: impl Fn(ControlId<Key>) -> M + 'a,
    ) -> Element<'a, M> {
        self.wrap_as(id, enabled, invalid, Outline::Box, content, on_claim)
    }

    /// `wrap` with a chosen outline: Live draws a Slider's and Dial's focus as corner brackets.
    pub(crate) fn wrap_as<'a, M: 'a>(
        &self,
        id: ControlId<Key>,
        enabled: bool,
        invalid: bool,
        shape: Outline,
        content: impl Into<Element<'a, M>>,
        on_claim: impl Fn(ControlId<Key>) -> M + 'a,
    ) -> Element<'a, M> {
        Element::new(self.slot(id, enabled, invalid, shape, content, on_claim))
    }

    /// A selected toggle uses the same action for Enter as for a pointer click.
    pub(crate) fn wrap_enter<'a, M: Clone + 'a>(
        &self,
        id: ControlId<Key>,
        enabled: bool,
        invalid: bool,
        content: impl Into<Element<'a, M>>,
        on_claim: impl Fn(ControlId<Key>) -> M + 'a,
        on_enter: M,
    ) -> Element<'a, M> {
        let mut slot = self.slot(id, enabled, invalid, Outline::Box, content, on_claim);
        slot.on_enter = Some(Box::new(move || on_enter.clone()));
        Element::new(slot)
    }

    fn slot<'a, M: 'a>(
        &self,
        id: ControlId<Key>,
        enabled: bool,
        invalid: bool,
        shape: Outline,
        content: impl Into<Element<'a, M>>,
        on_claim: impl Fn(ControlId<Key>) -> M + 'a,
    ) -> Focusable<'a, M, Key> {
        Focusable {
            content: content.into(),
            id,
            enabled,
            shape,
            selected: self.focus.has(id),
            outlined: self.focus.has(id) && !invalid,
            on_claim: Box::new(on_claim),
            on_enter: None,
            theme: self.theme,
        }
    }
}

/// How a focused control is outlined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outline {
    /// The widget paints its own selected state (flat Chrome numeric faces).
    None,
    /// A 1 px stroke all round, following the control's corners.
    Box,
    /// A 1 px stroke all round, as a circle (a round switch such as the device Activator).
    Round,
    /// An L at each corner, as Live draws a Slider's or Dial's focus.
    Corners,
}

struct Focusable<'a, M, Key> {
    content: Element<'a, M>,
    id: ControlId<Key>,
    enabled: bool,
    shape: Outline,
    outlined: bool,
    selected: bool,
    on_enter: Option<Box<dyn Fn() -> M + 'a>>,
    on_claim: Box<dyn Fn(ControlId<Key>) -> M + 'a>,
    theme: crate::control::Theme,
}

/// The eight 1 px bars of four corner brackets with arms `arm` long, inside `bounds`.
pub(crate) fn corner_brackets(pixels: Pixels, bounds: Rectangle, arm: f32) -> [Rectangle; 8] {
    let arm = arm.min(bounds.width / 2.0).min(bounds.height / 2.0);
    let (right, bottom) = (bounds.x + bounds.width, bounds.y + bounds.height);
    let bar = |x, y, width, height| {
        Rectangle::new(iced::Point::new(x, y), iced::Size::new(width, height))
    };
    let line = pixels.line(1.0);
    [
        bar(bounds.x, bounds.y, arm, line),
        bar(bounds.x, bounds.y, line, arm),
        bar(right - arm, bounds.y, arm, line),
        bar(right - line, bounds.y, line, arm),
        bar(bounds.x, bottom - line, arm, line),
        bar(bounds.x, bottom - arm, line, arm),
        bar(right - arm, bottom - line, arm, line),
        bar(right - line, bottom - arm, line, arm),
    ]
}

/// The outline round a control at `bounds` that the keys go to: twice as thick as the edge of a field at rest,
/// the second half outside it, so the control's own room stays as it is. Measured in Live 12 in its light theme
/// on 2026-12-30; one thickness in every theme. It is twice the edge as drawn, not two points fitted by themselves:
/// between whole scales that came out a pixel less, and the field's own edge showed inside it.
fn focus_outline(theme: &crate::control::Theme, bounds: Rectangle, corner: f32) -> renderer::Quad {
    let edge = theme.pixels.line(1.0);
    // On the pixels that the control's own edge takes.
    let pixels = theme.pixels;
    let (x, y) = (pixels.place(bounds.x), pixels.place(bounds.y));
    let size = Size::new(
        pixels.place(bounds.x + bounds.width) - x,
        pixels.place(bounds.y + bounds.height) - y,
    );
    renderer::Quad {
        bounds: Rectangle::new(iced::Point::new(x, y), size).expand(edge),
        border: iced::Border {
            color: theme.focus_stroke,
            width: theme.pixels.line(2.0 * edge),
            radius: (corner + edge).into(),
        },
        ..Default::default()
    }
}

/// Where `outline`, round a control at `bounds`, may draw, `viewport` being where the control may. One flush with the
/// end of a list still has the half outside it; one that the list cuts has no line along the cut.
fn outline_room(outline: Rectangle, bounds: Rectangle, viewport: Rectangle) -> Rectangle {
    let far = |area: Rectangle| (area.x + area.width, area.y + area.height);
    let ((right, bottom), (shown_right, shown_bottom)) = (far(bounds), far(viewport));
    let (out_right, out_bottom) = far(outline);
    let start = |whole: bool, shown: f32, out: f32| if whole { shown.min(out) } else { shown };
    let end = |whole: bool, shown: f32, out: f32| if whole { shown.max(out) } else { shown };
    let x = start(bounds.x >= viewport.x, viewport.x, outline.x);
    let y = start(bounds.y >= viewport.y, viewport.y, outline.y);
    let right = end(right <= shown_right, shown_right, out_right);
    let bottom = end(bottom <= shown_bottom, shown_bottom, out_bottom);
    Rectangle::new(iced::Point::new(x, y), Size::new(right - x, bottom - y))
}

/// The brackets of a focused control, over one that something else holds: a handle elsewhere that sets its
/// value. They take no event.
pub(crate) struct Brackets(pub crate::control::Theme);

impl<M> Widget<M, Theme, Renderer> for Brackets {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        for bounds in corner_brackets(
            self.0.pixels,
            layout.bounds(),
            crate::style::detail::FOCUS_BRACKET_ARM,
        ) {
            let quad = renderer::Quad {
                bounds,
                ..Default::default()
            };
            renderer.fill_quad(quad, self.0.focus_stroke);
        }
    }
}

/// Lets an outer wrapper find inner ones, so the deepest control keeps the click.
/// A focusable control's id, and whether it is enabled: Tab passes over a dimmed one.
struct Marker<Key>(ControlId<Key>, bool);

/// The control that begins where an operation passes `state`, and whether it is enabled.
pub(crate) fn marked<Key: ControlKey>(state: &dyn Any) -> Option<(ControlId<Key>, bool)> {
    (state.downcast_ref::<Marker<Key>>()).map(|marker| (marker.0, marker.1))
}

/// Whether `state`, as an operation passes it, says that the control `id` begins here.
pub(crate) fn marks<Key: ControlKey>(state: &dyn Any, id: ControlId<Key>) -> bool {
    marked(state).is_some_and(|(marked, _)| marked == id)
}

/// Whether a text field has the keyboard, told to every control that Return presses, or whose list Down
/// opens, before that key goes to the window (`control::key_gate`): it is the field's then, though the
/// control still has its outline.
pub(crate) struct KeyIsTyped(pub(crate) bool);

/// Locate the rendered control, after layout, so keyboard-opened popovers can anchor to it.
pub(crate) fn bounds<Key: ControlKey>(id: ControlId<Key>) -> iced::Task<Option<Rectangle>> {
    iced::advanced::widget::operate(ControlBounds::new(id))
}

/// The control whose field has the keyboard. Yields nothing where no registered control's has.
pub(crate) fn with_keyboard<Key: ControlKey>() -> iced::Task<ControlId<Key>> {
    iced::advanced::widget::operate(WithKeyboard {
        last: None,
        found: None,
    })
}

struct WithKeyboard<Key> {
    /// The last control passed, and where: a field inside it is its own.
    last: Option<(ControlId<Key>, Rectangle)>,
    found: Option<ControlId<Key>>,
}

impl<Key: ControlKey> Operation<ControlId<Key>> for WithKeyboard<Key> {
    fn custom(&mut self, _: Option<&widget::Id>, bounds: Rectangle, state: &mut dyn Any) {
        if let Some(marker) = state.downcast_ref::<Marker<Key>>() {
            self.last = Some((marker.0, bounds));
        }
    }
    fn focusable(
        &mut self,
        _: Option<&widget::Id>,
        bounds: Rectangle,
        state: &mut dyn widget::operation::Focusable,
    ) {
        if state.is_focused()
            && let Some((id, control)) = self.last
            && control.contains(bounds.center())
        {
            self.found = Some(id);
        }
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<ControlId<Key>>)) {
        operate(self);
    }
    fn finish(&self) -> widget::operation::Outcome<ControlId<Key>> {
        match self.found {
            Some(id) => widget::operation::Outcome::Some(id),
            None => widget::operation::Outcome::None,
        }
    }
}

struct ControlBounds<Key> {
    id: ControlId<Key>,
    found: Option<Rectangle>,
    depth: usize,
    scrolls: Vec<(usize, Vector, Option<Rectangle>)>,
}

impl<Key> ControlBounds<Key> {
    fn new(id: ControlId<Key>) -> Self {
        Self {
            id,
            found: None,
            depth: 0,
            scrolls: Vec::new(),
        }
    }
}

impl<Key: ControlKey> Operation<Option<Rectangle>> for ControlBounds<Key> {
    fn custom(&mut self, _: Option<&widget::Id>, bounds: Rectangle, state: &mut dyn Any) {
        if state
            .downcast_ref::<Marker<Key>>()
            .is_some_and(|marker| marker.0 == self.id)
        {
            self.found = match self.scrolls.last() {
                Some((_, translation, clip)) => {
                    clip.and_then(|clip| (bounds - *translation).intersection(&clip))
                }
                None => Some(bounds),
            }
            .filter(|bounds| bounds.width > 0.0 && bounds.height > 0.0);
        }
    }
    fn scrollable(
        &mut self,
        _: Option<&widget::Id>,
        bounds: Rectangle,
        _: Rectangle,
        translation: Vector,
        _: &mut dyn widget::operation::Scrollable,
    ) {
        let (parent_translation, parent_clip) = self
            .scrolls
            .last()
            .map(|(_, translation, clip)| (*translation, *clip))
            .unwrap_or((Vector::ZERO, Some(bounds)));
        let clip = parent_clip.and_then(|clip| (bounds - parent_translation).intersection(&clip));
        self.scrolls
            .push((self.depth, parent_translation + translation, clip));
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Option<Rectangle>>)) {
        self.depth += 1;
        operate(self);
        self.depth -= 1;
        self.scrolls.retain(|(depth, _, _)| *depth < self.depth);
    }
    fn finish(&self) -> widget::operation::Outcome<Option<Rectangle>> {
        widget::operation::Outcome::Some(self.found)
    }
}

struct Probe<Key> {
    inner_at: Option<iced::Point>,
    hit: bool,
    key: std::marker::PhantomData<Key>,
}

impl<Key: ControlKey> Operation for Probe<Key> {
    fn custom(&mut self, _: Option<&widget::Id>, bounds: Rectangle, state: &mut dyn Any) {
        if let Some(point) = self.inner_at
            && state.is::<Marker<Key>>()
            && bounds.contains(point)
        {
            self.hit = true;
        }
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

impl<M, Key: ControlKey> Widget<M, Theme, Renderer> for Focusable<'_, M, Key> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Marker<Key>>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(KeyIsTyped(false))
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.custom(None, layout.bounds(), &mut Marker(self.id, self.enabled));
        if self.on_enter.is_some() {
            operation.custom(
                None,
                layout.bounds(),
                tree.state.downcast_mut::<KeyIsTyped>(),
            );
        }
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
        let was_captured = shell.is_event_captured();
        if !was_captured
            && self.enabled
            && self.selected
            && !tree.state.downcast_ref::<KeyIsTyped>().0
            && let Some(activate) = &self.on_enter
            && let Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter),
                modifiers,
                repeat,
                ..
            }) = event
            && *modifiers == iced::keyboard::Modifiers::NONE
        {
            if !repeat {
                shell.publish(activate());
            }
            shell.capture_event();
            return;
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if !self.enabled
            || was_captured
            || !shell.is_event_captured()
            || !matches!(
                event,
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            )
        {
            return;
        }
        // Clipped controls must not claim a click that lands outside their visible area.
        let Some(point) = cursor
            .position()
            .filter(|p| viewport.contains(*p) && layout.bounds().contains(*p))
        else {
            return;
        };
        let mut probe = Probe::<Key> {
            inner_at: Some(point),
            hit: false,
            key: std::marker::PhantomData,
        };
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, &mut probe);
        if !probe.hit {
            shell.publish((self.on_claim)(self.id));
        }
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
            layout,
            cursor,
            viewport,
            renderer,
        )
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
        let bounds = layout.bounds();
        if self.outlined && self.enabled && bounds.intersects(viewport) {
            let theme = self.theme;
            let corner = match self.shape {
                Outline::Round => bounds.width.min(bounds.height) / 2.0,
                _ => crate::style::detail::CORNER_CONTROL,
            };
            let outline = focus_outline(&theme, bounds, corner);
            let room = outline_room(outline.bounds, bounds, *viewport);
            // Render after the child's canvas geometry. Renderers batch quads before canvas
            // primitives within a layer, even when fill_quad is called after the child draws.
            renderer.with_layer(room, |renderer| match self.shape {
                Outline::None => {}
                Outline::Box | Outline::Round => renderer.fill_quad(outline, Color::TRANSPARENT),
                Outline::Corners => {
                    for bracket in corner_brackets(
                        theme.pixels,
                        bounds,
                        crate::style::detail::FOCUS_BRACKET_ARM,
                    ) {
                        renderer.fill_quad(
                            renderer::Quad {
                                bounds: bracket,
                                ..Default::default()
                            },
                            theme.focus_stroke,
                        );
                    }
                }
            });
        }
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) mod test_registry;
