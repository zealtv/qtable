//! A hit's colour: a swatch beside its hex text, and the picker the swatch opens.
//!
//! A hand on the picker shows the colour in the hit's field until it lets go, and that is one edit.
use super::lane_view::picker::{CLEAR, FIELD, INSET, POPUP_GAP, POPUP_STRIP, WIDTH};
use super::{Message, field_key};
use crate::app::App;
use crate::control::colour::{Bar, Part, Picked, Picker};
use crate::control::menu::{self, Anchor};
use crate::control_focus::View;
use crate::drafts::{ClipField, Control, ControlId, Controls, DraftKey};
use crate::info::Id;
use crate::overlay::Overlay;
use iced::widget::{Space, column, container, row};
use iced::{Element, Rectangle, Size, Task};
use qtable_engine::model::{OscArgument, PickedColour, Rgba, TrackId};

/// The swatch's width, before the text.
const SWATCH: f32 = 28.0;
const BAR: &str = "hit-swatch";
const PARTS: [&str; 3] = ["hit-colour", "hit-brightness", "hit-alpha"];

/// One argument of a hit, by their places.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub(super) track: TrackId,
    pub(super) slot: usize,
    pub(super) event: usize,
    pub(super) argument: usize,
}

impl Place {
    fn draft(self) -> DraftKey {
        let (event, argument) = (self.event, self.argument);
        let field = ClipField::EventArgument { event, argument };
        field_key(self.track, self.slot, field)
    }

    /// The colour the hit holds there.
    fn stored(self, app: &App) -> Option<Rgba> {
        let clip = app.project().clip(self.track, self.slot)?;
        match clip.events.get(self.event)?.arguments.get(self.argument)? {
            OscArgument::Colour(colour) => Some(*colour),
            _ => None,
        }
    }

    fn set(self, colour: Rgba) -> Message {
        let text = colour.to_string();
        let kind = super::ArgKind::Colour.name().into();
        Message::Argument(self.track, self.slot, self.event, self.argument, kind, text)
    }
}

/// The swatch, then `text`, the field of its hex: `shown` is what stands in that, if it is a colour.
pub(super) fn field(
    controls: &Controls<'_>,
    place: Place,
    shown: &str,
    stored: Rgba,
    text: Element<'static, Message>,
) -> Element<'static, Message> {
    let colour = Rgba::parse(shown).unwrap_or(stored);
    let kind = Bar {
        colour: PickedColour::of_rgba(colour, None),
        clip: None,
    };
    let id = ControlId::field_action(View::Clip, place.draft(), BAR);
    let bar = Control::new(id, Id::HitSwatch, kind);
    let size = Size::new(SWATCH, crate::style::detail::CONTROL_HEIGHT);
    let open = Some(Message::OpenHitPicker(place, id));
    row![controls.colour_bar(bar, size, Vec::new(), open), text]
        .spacing(crate::style::detail::CONTROL_GAP)
        .into()
}

/// The picker over a hit's swatch, with its place once that is known, and the colour a hand gave last.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Open {
    place: Place,
    bar: ControlId,
    under: Option<Rectangle>,
    last: Option<PickedColour>,
}

impl Open {
    fn colour(&self, app: &App) -> Option<PickedColour> {
        let stored = self.place.stored(app)?;
        let held = app.drafts.values.get(&self.place.draft());
        let held = held.and_then(|text| Rgba::parse(text));
        Some(PickedColour::of_rgba(held.unwrap_or(stored), self.last))
    }
}

pub(crate) fn open(app: &mut App, place: Place, bar: ControlId) -> Task<crate::messages::Message> {
    app.open_overlay(Overlay::HitPicker(Open {
        place,
        bar,
        under: None,
        last: None,
    }));
    crate::control_focus::bounds(bar)
        .map(|bounds| crate::messages::Message::Inspector(Message::HitPickerAt(bounds)))
}

/// Places the popup at its swatch. One that is not on screen closes it.
pub(crate) fn anchor(app: &mut App, bounds: Option<Rectangle>) {
    let Some(Overlay::HitPicker(open)) = &mut app.overlay else {
        return;
    };
    if open.under.is_none() {
        open.under = bounds;
        if bounds.is_none() {
            app.close_overlay();
        }
    }
}

/// Whether the hit is still there, chosen, and holds a colour.
pub(crate) fn still_valid(app: &App, open: &Open) -> bool {
    let place = open.place;
    let chosen = app.clip_view.editor.selected;
    let chosen = chosen.is_some_and(|(key, event)| {
        (key.track, key.slot, event) == (place.track, place.slot, place.event)
    });
    !app.map_mode.on
        && chosen
        && crate::detail_switch::shows(app, crate::detail_switch::View::Clip)
        && place.stored(app).is_some()
}

/// The popup has closed: its swatch is the selected control again, and a colour no hand let go of goes.
pub(crate) fn closed(app: &mut App, open: &Open) {
    app.drafts.forget(open.place.draft());
    app.control_focus.claim(open.bar);
}

/// What a hand asks of the picker.
pub(crate) fn pick(app: &mut App, asked: Picked) {
    let Some(Overlay::HitPicker(open)) = &mut app.overlay else {
        return;
    };
    let place = open.place;
    let (colour, release) = match asked {
        Picked::Change(colour) => (colour, false),
        Picked::Release(colour) => (colour, true),
        // A hit has no default to go back to.
        Picked::Home => return,
    };
    open.last = Some(colour);
    let draft = place.draft();
    if release {
        app.drafts.forget(draft);
        super::super::inspector_update::handle_inspector(app, place.set(colour.rgba()));
    } else {
        app.drafts.values.insert(draft, colour.rgba().to_string());
    }
}

/// The popup: the field of hue and saturation, then brightness and alpha.
pub(crate) fn popup<'a>(
    app: &'a App,
    open: &Open,
) -> Option<Element<'a, crate::messages::Message>> {
    let under = open.under?;
    let open = open.clone();
    let close = crate::messages::Message::CloseOverlay;
    Some(menu::layer(Anchor::below(under, CLEAR), close, move || {
        let Some(colour) = open.colour(app) else {
            return (Space::new().into(), Size::ZERO);
        };
        let frame = menu::panel_height(app.theme.pixels, 0.0);
        let across = WIDTH - frame - 2.0 * INSET;
        let part = |at: usize, part: Part, help: Id, height: f32| {
            let kind = Picker {
                part,
                colour,
                clip: None,
                course: None,
                in_popup: true,
            };
            let id = ControlId::field_action(View::Clip, open.place.draft(), PARTS[at]);
            let control = Control::new(id, help, kind);
            let on_pick = |asked| crate::messages::Message::Inspector(Message::HitPicked(asked));
            let size = Size::new(across, height);
            let controls = app.controls();
            controls.colour_picker(control, size, true, Vec::new(), on_pick)
        };
        let picker = column![
            part(0, Part::Field, Id::HitColour, FIELD),
            part(1, Part::Brightness, Id::HitBrightness, POPUP_STRIP),
            part(2, Part::Alpha, Id::HitAlpha, POPUP_STRIP),
        ]
        .spacing(POPUP_GAP);
        let height = INSET + FIELD + 2.0 * (POPUP_GAP + POPUP_STRIP) + INSET;
        let content = container(picker).padding(INSET).height(height);
        let size = Size::new(WIDTH, height + frame);
        (menu::panel(content, WIDTH, &app.theme).into(), size)
    }))
}

#[cfg(test)]
pub(crate) mod tests;
