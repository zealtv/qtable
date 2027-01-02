//! Detail View vocabulary derived on 2026-10-11.
//! These constructors leave edits and collapse state with the caller.
use crate::control::widgets::{self as control_widgets, Looks};
use crate::control::{self, State, Theme};
use iced::widget::{Button, Container, Row, button, container, row, text};
use iced::{Border, Color, Element, Font, Length, alignment};

// Not used yet: the clip view takes the interactive chance control later.
#[allow(dead_code)]
pub(crate) mod chance;

/// Corner radii in logical px, measured on Live 12: a view's frame (Session, Browser, Clip,
/// Device, Info, Settings), a device frame, a cell or panel inside a device, and a control
/// (field, button, toggle, readout). Sizes, so the same in every theme.
pub const CORNER_VIEW: f32 = 4.0;
pub const CORNER_DEVICE: f32 = 3.0;
pub const CORNER_CELL: f32 = 2.0;
pub const CORNER_CONTROL: f32 = 1.0;
/// Length of one arm of the focus brackets drawn on a Slider or Dial.
pub const FOCUS_BRACKET_ARM: f32 = 4.0;
/// Logical pixels chosen for qtable, rather than measurements of Live's font.
pub const TEXT_SIZE: u32 = 11;
/// Many lines of text to type in (`control/tall_text.rs`): the letters and the rows they stand on, the column of
/// line numbers, and the space about the text. qtable's own choices, 2027-01-01.
pub const TALL_TEXT_SIZE: f32 = 12.0;
pub const TALL_TEXT_ROW: f32 = 16.0;
pub const TALL_TEXT_GUTTER: f32 = 30.0;
pub const TALL_TEXT_INSET: f32 = 4.0;
/// Its line numbers, the space right of them, and the bar left of a marked one's.
pub const TALL_TEXT_NUMBER_SIZE: f32 = 10.0;
pub const TALL_TEXT_NUMBER_INSET: f32 = 6.0;
pub const TALL_TEXT_BAR: f32 = 2.0;
/// A popup of full message text: maximum width and visible body rows before scrolling.
pub const MESSAGE_POPUP_MAX_WIDTH: f32 = 520.0;
pub const MESSAGE_POPUP_ROWS: usize = 16;
pub const HEADER_SIZE: u32 = 12;
/// The one compact size: Session strip labels and values, the Mixer Solo and Surface face compact
/// fields (the mixer live layout, 2026-10-12). Popup lists use `TEXT_SIZE` (the popup menu work, 2026-11-02).
pub const COMPACT_TEXT_SIZE: u32 = 10;
/// A device section heading's dim text, drawn in its `DEVICE_HEADING_ROW`.
pub const HEADING_TEXT_SIZE: u32 = 10;
/// A dim note after a popup list row's label (the route checklist's "(off)").
pub const NOTE_TEXT_SIZE: u32 = 9;
/// The variables' names in the mark of an entry that takes them.
pub const VARIABLE_MARK_SIZE: u32 = 10;
pub const CONTROL_HEIGHT: f32 = 20.0;
pub const HEADER_HEIGHT: f32 = 22.0;
/// One tab of a view switch (the clip editor's Events | Envelopes | Overview): equal widths that
/// fit "Envelopes" with Live's side margins.
pub const VIEW_TAB_WIDTH: f32 = 68.0;
/// The clip editor's Message field at its widest: room for a typical message with its values,
/// while the bar stays a bar (design of 2026-12-13, mockup 1).
pub const MESSAGE_FIELD_WIDTH: f32 = 430.0;
/// The Envelopes tab's value scale: the only room left of its lane, as Live's Envelopes editor
/// keeps only its +24 … -24 scale there. Fits
/// "100.00" or a short level name at `TEXT_SIZE`.
pub const VALUE_SCALE_WIDTH: f32 = 52.0;
/// Space between a value-scale label and the lane's left rule.
pub const VALUE_SCALE_INSET: f32 = 6.0;
/// Clip timeline insert strip, immediately below the loop brace.
pub const INSERT_STRIP_TOP: f32 = 29.0;
/// Clip ruler marker rows: Start/End flags above the independent loop brace.
pub const CLIP_FLAG_TOP: f32 = 10.0;
pub const CLIP_FLAG_BOTTOM: f32 = 19.0;
pub const CLIP_FLAG_WIDTH: f32 = 6.0;
pub const CLIP_BRACE_TOP: f32 = 20.0;
/// The ruler's numbered tick, after Live's: it runs from here down to the brace, with a foot
/// this long pointing right at its top, and its number this far to its right. It stands taller
/// than Live's 5 pt because the Start and End flags share the number row.
pub const RULER_TICK_TOP: f32 = 6.0;
pub const RULER_TICK_FOOT: f32 = 3.0;
pub const RULER_LABEL_INSET: f32 = 5.0;
/// The short ticks between the numbers, standing on the brace.
pub const RULER_MINOR_TICK: f32 = 3.0;
/// The least spacing between ruler numbers, and the room a number keeps beyond its own text:
/// inside the 33 to 46 pt that Live 12's numbers kept (observed 2026-11-18 and 2026-12-16).
pub const RULER_LABEL_GAP: f32 = 40.0;
pub const RULER_LABEL_PAD: f32 = 10.0;
/// Short ticks closer than this are left out.
pub const RULER_MIN_TICK_GAP: f32 = 5.0;
/// The narrowest time band: a band spans the finest of a beat, a bar, 2, 4, 8 … bars that is
/// at least this wide, so the bands follow the zoom as Live's do.
pub const TIME_BAND_WIDTH: f32 = 96.0;
pub const CLIP_MARKER_HIT_SLOP: f32 = 7.0;
pub const CLIP_MARKER_DRAG_THRESHOLD: f32 = 3.0;
pub const INSERT_MARKER_HALF: f32 = 3.0;
pub const INSERT_MARKER_INSET: f32 = 2.0;
pub const DEVICE_TITLE_HEIGHT: f32 = 20.0;
/// A device title strip's side padding, and the space between its Activator, name and disclosure.
pub const DEVICE_TITLE_INSET: f32 = 6.0;
pub const DEVICE_TITLE_SPACING: f32 = 6.0;
/// The round device Activator: its radius is half this size, not a corner token.
pub const DEVICE_ACTIVATOR_SIZE: f32 = 12.0;
/// The device title's fold button: a square as tall as the title strip.
pub const DEVICE_DISCLOSURE_SIZE: f32 = DEVICE_TITLE_HEIGHT;
pub const DEVICE_BODY_HEIGHT: f32 = 169.0;
pub const CHAIN_INSET: f32 = 4.0;
/// Space between neighbouring devices (and the Mixer), where the chain background shows through.
/// A later meter or activity strip can fill it.
pub const CHAIN_GAP: f32 = 8.0;
pub const DETAIL_INSET: f32 = 6.0;
/// The status bar's Clip and Device View triangle toggles: squares as tall as their selectors
/// (Live's are about 19 pt; 18 here to match the 96 x 18 and 72 x 18 selectors), as the accepted
/// layout design of 2026-12-16 draws them.
pub const VIEW_TOGGLE_SIZE: f32 = 18.0;
/// The toggle's filled triangle: its long side, across the direction it points.
pub const VIEW_TOGGLE_TRIANGLE: f32 = 8.0;
/// Between the Clip pair (toggle and selector) and the Device pair, as in Live's status bar.
pub const VIEW_PAIR_GAP: f32 = 8.0;
/// Device frame, chain insets, track title and outer Detail View insets.
pub const DEVICE_DETAIL_HEIGHT: f32 = DEVICE_TITLE_HEIGHT
    + DEVICE_BODY_HEIGHT
    + 2.0 * CHAIN_INSET
    + SCROLLBAR_GUTTER
    + HEADER_HEIGHT
    + 2.0 * DETAIL_INSET;
pub const LABEL_GAP: f32 = 2.0;
pub const CONTROL_GAP: f32 = 4.0;
/// Between the line fields of a block's stack (a message lane's or a Triggers row's lines),
/// as a list's rows sit apart.
pub const BLOCK_LINE_GAP: f32 = 2.0;
/// Live insertion line: two logical pixels (four native pixels on Retina).
pub const TRACK_DROP_LINE: f32 = 2.0;
pub const INTO_MARKER_ALPHA: f32 = 0.5;
/// The ground behind selected text in a field, as a share of the selection colour.
pub const TEXT_SELECTION_ALPHA: f32 = 0.4;
/// Dimmed route pips, checklist rows and timeline markers.
pub const DIM_ALPHA: f32 = 0.45;
/// Live's `NonEditableAutomationAlpha` (127 of 255): other envelopes behind the one being edited.
pub const NON_EDITABLE_ALPHA: f32 = 127.0 / 255.0;
/// Device cells and their compact fields.
pub const DEVICE_CELL_WIDTH: f32 = 118.0;
pub const DEVICE_CELL_EDGE: f32 = 1.0;
pub const DEVICE_CELL_STRIP: f32 = 18.0;
pub const DEVICE_LABEL_ROW: f32 = 14.0;
pub const DEVICE_ROW_GAP: f32 = 2.0;
pub const DEVICE_CELL_PADDING: f32 = CONTROL_GAP - DEVICE_CELL_EDGE;
pub const DEVICE_LABELLED_ROW: f32 = DEVICE_LABEL_ROW + LABEL_GAP + CONTROL_HEIGHT;
pub const DEVICE_CONTROL_WIDTH: f32 = DEVICE_CELL_WIDTH - 2.0 * CONTROL_GAP;
pub const DEVICE_NUMBER_WIDTH: f32 = (DEVICE_CONTROL_WIDTH - CONTROL_GAP) / 2.0;
/// Short choices keep room for their arrow and the full option text.
pub const DEVICE_CHOICE_WIDTH: f32 = 72.0;
/// A section heading above a run of cells: dim text, a 1 px rule, then a gap to the cells below.
pub const DEVICE_HEADING_ROW: f32 = 12.0;
pub const DEVICE_HEADING_GAP: f32 = 2.0;
pub const DEVICE_HEADING: f32 = DEVICE_HEADING_ROW + DEVICE_CELL_EDGE + DEVICE_HEADING_GAP;
/// A device body's edge to its outermost cell, after Live's CC Control. The Surface face and
/// the Mixer device share it.
pub const DEVICE_BODY_INSET: f32 = CONTROL_GAP;
/// The Triggers face (decided 2026-12-23): a heading, the list of rows and a foot. Open it is wider, for
/// a Name column.
pub const TRIGGERS_WIDTH: f32 = 240.0;
pub const TRIGGERS_EXPANDED_WIDTH: f32 = 412.0;
/// The list: seven rows, closed or open.
pub const TRIGGERS_LIST_HEIGHT: f32 = 118.0;
/// The foot, as high as the fields it has open, and what stands between it and the list.
pub const TRIGGERS_FOOT_HEIGHT: f32 = CONTROL_HEIGHT;
pub const TRIGGERS_FOOT_GAP: f32 = 2.0 * CONTROL_GAP;
/// Where the text of the new-row field starts, so its prompt without a frame stands at the same place.
pub const TRIGGERS_FIELD_LEAD: f32 = 3.0;
/// What a list that scrolls keeps at its right: room for its scrollbar, clear of the pads.
pub const TRIGGERS_SCROLL_ROOM: f32 = TRIGGERS_STRIP_WIDTH + 3.0;
/// The scrollbar with a tick for each row.
pub const TRIGGERS_STRIP_WIDTH: f32 = 9.0;
/// Closed, a row is a pad: this high where the list is long, and up to this where it is short.
pub const TRIGGERS_PAD_HEIGHT: f32 = 15.0;
pub const TRIGGERS_PAD_MOST: f32 = 38.0;
/// Open, a row's number is the pad: 22 x 16, with 1 px between rows.
pub const TRIGGERS_ROW_HEIGHT: f32 = 16.0;
pub const TRIGGERS_ROW_GAP: f32 = 1.0;
pub const TRIGGERS_NUMBER_WIDTH: f32 = 22.0;
/// From a row's left edge to the end of its number.
pub const TRIGGERS_NUMBER_END: f32 = 17.0;
pub const TRIGGERS_NAME_WIDTH: f32 = 92.0;
/// The read-out of the note or key mapped to a row, with the 4 px at its right.
pub const TRIGGERS_NOTE_WIDTH: f32 = 34.0;
/// The square of a row that fires when the track stops, and the room it takes beside the note.
pub const TRIGGERS_STOP_MARK: f32 = 8.0;
pub const TRIGGERS_STOP_ROOM: f32 = TRIGGERS_STOP_MARK + CONTROL_GAP;
/// The device Path's field at the foot, open.
pub const TRIGGERS_PATH_WIDTH: f32 = 150.0;
/// The Monitor's expanded face: one cell as wide as a Surface's face plus its editor, and the
/// source column.
pub const MONITOR_WIDTH: f32 = 640.0;
/// The Monitor's collapsed face, which shows only the message rate.
pub const MONITOR_COLLAPSED_WIDTH: f32 = 120.0;
/// Controls in a cell's title strip fit inside the strip and its edge: the Monitor's toggles and
/// filter.
pub const DEVICE_STRIP_CONTROL_HEIGHT: f32 = DEVICE_CELL_STRIP - 2.0 * DEVICE_CELL_EDGE;
pub const MONITOR_CONTROL_HEIGHT: f32 = DEVICE_STRIP_CONTROL_HEIGHT;
/// The picture on the Particles face: a fixed box, so nothing beside it moves, and the room (the
/// device's bounds) letterboxed inside it at one scale for both axes.
pub const PARTICLES_DISPLAY_WIDTH: f32 = 180.0;
pub const PARTICLES_DISPLAY_HEIGHT: f32 = 138.0;
/// The Table/Log switch's two halves, Pause and Clear.
pub const MONITOR_TABLE_WIDTH: f32 = 34.0;
pub const MONITOR_LOG_WIDTH: f32 = 26.0;
pub const MONITOR_PAUSE_WIDTH: f32 = 40.0;
pub const MONITOR_CLEAR_WIDTH: f32 = 36.0;
/// Table and log columns that don't fill: the source, arguments, rate, count and age; the log's
/// time. The address fills what remains.
pub const MONITOR_ARGS_WIDTH: f32 = 150.0;
pub const MONITOR_RATE_WIDTH: f32 = 34.0;
pub const MONITOR_COUNT_WIDTH: f32 = 48.0;
pub const MONITOR_AGE_WIDTH: f32 = 44.0;
pub const MONITOR_TIME_WIDTH: f32 = 82.0;
/// Room for "8 Lead \u{b7} clip Lead Intro", a track-first name on an Output.
pub const MONITOR_SOURCE_WIDTH: f32 = 150.0;
/// The Output column of a Group's or Main's Monitor, between the address and the arguments.
pub const MONITOR_OUTPUT_WIDTH: f32 = 64.0;
/// The left column's Monitor view: Hold, the least room its arguments take (a third of the width,
/// up to `MONITOR_ARGS_WIDTH`), and the width from which each other column joins them and the
/// address, and from which its controls share one line.
pub const SENT_HOLD_WIDTH: f32 = 34.0;
/// Room for the heading "Arguments".
pub const SENT_ARGS_MIN_WIDTH: f32 = 46.0;
/// An Output's name until the counts join; from there it has `MONITOR_OUTPUT_WIDTH`.
pub const SENT_OUTPUT_MIN_WIDTH: f32 = 40.0;
pub const SENT_OUTPUT_FROM: f32 = 150.0;
pub const SENT_COUNT_FROM: f32 = 260.0;
pub const SENT_RATE_FROM: f32 = 300.0;
pub const SENT_TIME_FROM: f32 = 300.0;
pub const SENT_SOURCE_FROM: f32 = 460.0;
pub const SENT_AGE_FROM: f32 = 510.0;
pub const SENT_ONE_LINE_FROM: f32 = 440.0;

/// A scrolling column of cells: its 2 px scrollbar and 2 px spacing, beside the cells.
pub const DEVICE_SCROLL_GUTTER: f32 = 4.0;
/// A Session strip band's inset: the Path, Mixer, Output and Throughput bands.
pub const STRIP_INSET: f32 = 4.0;
/// A strip's Activator and Solo: two equal columns across the strip's inner width (a 104 px
/// column less `STRIP_INSET` on each side), `CONTROL_GAP` apart and `CONTROL_HEIGHT` tall.
pub const STRIP_SWITCH_WIDTH: f32 = 46.0;
/// One row of a popup list: the context and sections menus, the choosers and the route checklist.
pub const MENU_ROW_HEIGHT: f32 = 20.0;
/// Popup list geometry, measured on Live 12's dark menus (the envelope-point menu and
/// the sections menu,
/// sampled 2026-11-02 by the popup menu work): the check column starts 4 px inside the frame, labels
/// at 15 px, and shortcuts end 8 px before it. A separator is a 1 px rule across the whole
/// width with 4 px above and below. Rows sit flush against the 1 px frame.
pub const MENU_CHECK_INSET: f32 = 4.0;
pub const MENU_LABEL_INSET: f32 = 15.0;
pub const MENU_SHORTCUT_INSET: f32 = 8.0;
pub const MENU_SEPARATOR_HEIGHT: f32 = 9.0;
pub const MENU_FRAME: f32 = 1.0;
/// Room for a mark and its gap before a row's label (a route pip, a chooser's LED), so labels line up
/// whether or not a row shows one. qtable choice.
pub const MENU_LEAD_WIDTH: f32 = 14.0;
/// The colour swatches (`control::swatches`), 14 across. A context menu has room for wide ones; the
/// clip inspector's column takes whole points of what its insets leave.
pub const SWATCH_HEIGHT: f32 = 14.0;
pub const SWATCH_GAP: f32 = 2.0;
pub const MENU_SWATCH_WIDTH: f32 = 16.0;
pub const PANEL_SWATCH_WIDTH: f32 = 14.0;
/// One row of the Surface editor's inline fields (`Controls::inline`).
pub const INLINE_ROW_HEIGHT: f32 = 22.0;
/// The stroke around a region (`focus::border`). iced draws a container's border over its own
/// bounds and lays its content out against them, so a region whose content paints its own
/// background (the mapping list's title strips) pads by this much to stay inside the stroke.
pub const REGION_FRAME: f32 = 1.0;
/// The mapping list in Map Mode: Live's identifying columns Ch, Note/Control, Path and Name
/// (the v3.10 design, 2026-11-15). Path and Name share what the fixed columns leave equally.
pub const MAPPING_CHANNEL_WIDTH: f32 = 22.0;
pub const MAPPING_SOURCE_WIDTH: f32 = 64.0;
/// Least room each of Path and Name keeps. Below it, the rows scroll sideways inside the list
/// instead of widening it.
pub const MAPPING_TEXT_MIN_WIDTH: f32 = 48.0;
/// The list's title strip ("MIDI Mappings") and its column titles, each one row this tall.
pub const MAPPING_STRIP_HEIGHT: f32 = 20.0;
/// Rows the list keeps above the inspector in a short window; the inspector scrolls instead.
pub const MAPPING_LIST_MIN_ROWS: f32 = 3.0;
/// The mapping inspector, pinned under the list: tall enough for its tallest case (an absolute
/// CC on a number, with a two-line Path), so selecting another row never moves the list.
pub const MAPPING_INSPECTOR_HEIGHT: f32 = 204.0;
/// The mapping inspector's padding: the space between its edge and its title strip's text, and
/// between its edge and its settings. Up from 4 px after the v3.10 tour ("a little bit" more
/// room); the panel's width stays `MAPPING_INSPECTOR_MIN_WIDTH`, so the settings get 2 x this less.
pub const MAPPING_INSPECTOR_INSET: f32 = 8.0;
/// The Browser's width before anyone drags its divider. Map Mode's list and inspector are sized
/// against it (`MAPPING_INSPECTOR_MIN_WIDTH`), so they fit at the default without scrolling.
pub const DEFAULT_BROWSER_WIDTH: f32 = 220.0;
/// The left column's header, and a view's tab in it: three tabs and a tool button fit the column at its first
/// width. The least is what a tab of three letters needs, to which the last gives way in a narrower column.
pub const COLUMN_HEADER_HEIGHT: f32 = 20.0;
pub const COLUMN_TAB_WIDTH: f32 = 48.0;
pub const COLUMN_TAB_LEAST: f32 = 28.0;
pub const COLUMN_TAB_HEIGHT: f32 = 16.0;
/// The inspector's least content width: the default Browser inside its `REGION_FRAME` on both
/// sides. A narrower Browser scrolls the inspector sideways instead of squeezing its columns.
pub const MAPPING_INSPECTOR_MIN_WIDTH: f32 = DEFAULT_BROWSER_WIDTH - 2.0 * REGION_FRAME;
/// The Mod tab's list: a row's Source from its edge, and its Depth at the other. Control takes the room between.
pub const MODULATION_SOURCE_WIDTH: f32 = 52.0;
pub const MODULATION_DEPTH_WIDTH: f32 = 44.0;
/// A heading over the rows to add, and the strip over those of one track.
pub const MODULATION_HEADING_HEIGHT: f32 = 17.0;
pub const MODULATION_UNDER_HEIGHT: f32 = 18.0;
/// How far a row stands in under its track's strip, and a control again under its device's row.
pub const MODULATION_INDENT: f32 = 8.0;
/// The Mod tab's inspector, pinned under the list: tall enough for a path on two lines, so selecting another
/// row never moves the list. A longer path scrolls the inspector.
pub const MODULATION_INSPECTOR_HEIGHT: f32 = 166.0;
/// The Info View beside the Detail View. A separate measure from the Output column, the
/// Browser's default width and `control::NAME_MAX_WIDTH`, which are also 220 today.
pub const INFO_VIEW_WIDTH: f32 = 220.0;
pub const PANEL_INSET: u16 = 8;
/// Thin scrollbar of the device chain's scrolling sections.
pub const SCROLLBAR_WIDTH: f32 = 4.0;
/// Space between a scrolling section's content and its scrollbar.
pub const SCROLLBAR_SPACING: f32 = 3.0;
/// Room a scrollbar takes from its section, so no control sits under it.
pub const SCROLLBAR_GUTTER: f32 = SCROLLBAR_WIDTH + SCROLLBAR_SPACING;

/// Colour title strip; pass the editable name widget as `content` when renaming.
pub fn title_bar<'a, M: 'a>(
    theme: Theme,
    colour: Color,
    content: impl Into<Element<'a, M>>,
) -> Container<'a, M> {
    container(content)
        .width(Length::Fill)
        .height(HEADER_HEIGHT)
        .padding([2, PANEL_INSET])
        .align_y(alignment::Vertical::Center)
        .style(move |_| container::Style {
            background: Some(colour.into()),
            text_color: Some(crate::control::theme::ink_on(&theme, colour)),
            ..Default::default()
        })
}

/// The weight of a title, a section's name and a figure that stands out in a row.
pub const HEADING_FONT: Font = Font {
    weight: iced::font::Weight::Semibold,
    ..Font::DEFAULT
};

/// Shared typography for title and section names.
pub fn heading<'a>(label: impl text::IntoFragment<'a>) -> iced::widget::Text<'a> {
    text(label).size(HEADER_SIZE).font(HEADING_FONT)
}

/// Full-width section affordance. `icon` is a caller-supplied section symbol,
/// never the disclosure triangle. Use None until a faithful icon is available.
// Collapse messages and state arrive with the clip view that depends on this.
#[allow(dead_code)]
pub fn section_header<'a, M: Clone + 'a>(
    theme: Theme,
    label: impl text::IntoFragment<'a>,
    icon: Option<Element<'a, M>>,
    expanded: bool,
    on_toggle: M,
) -> Button<'a, M> {
    let mut content = Row::new()
        .spacing(CONTROL_GAP)
        .align_y(alignment::Vertical::Center);
    if let Some(icon) = icon {
        content = content.push(icon);
    }
    content = content
        .push(heading(label).width(Length::Fill))
        .push(text(if expanded { "▼" } else { "◀" }).size(TEXT_SIZE));
    button(content)
        .width(Length::Fill)
        .height(HEADER_HEIGHT)
        .padding([2, PANEL_INSET])
        .on_press(on_toggle)
        .style(move |_, status| button::Style {
            background: Some(
                match status {
                    button::Status::Hovered | button::Status::Pressed => {
                        theme.detail_view_background
                    }
                    _ => theme.surface_highlight,
                }
                .into(),
            ),
            text_color: theme.control_foreground,
            border: Border::default(),
            ..Default::default()
        })
}

/// Scrollbar that reserves its gutter instead of drawing over the content.
pub fn scrollbar() -> iced::widget::scrollable::Scrollbar {
    overlay_scrollbar().spacing(SCROLLBAR_SPACING)
}

/// The left property column's scrollbar: a floating bar that draws inside the right inset,
/// `SCROLLBAR_WIDTH` wide with an equal margin each side of it, so it takes no room from the
/// content (a panel that scrolls and one that doesn't share a right edge).
pub fn column_scrollbar() -> iced::widget::scrollable::Scrollbar {
    overlay_scrollbar().margin((f32::from(PANEL_INSET) - SCROLLBAR_WIDTH) / 2.0)
}

/// Thin floating bar for the Session grid. Leaving spacing unset preserves its
/// overlay layout; even spacing(0) would reserve room in iced.
pub fn overlay_scrollbar() -> iced::widget::scrollable::Scrollbar {
    iced::widget::scrollable::Scrollbar::new()
        .width(SCROLLBAR_WIDTH)
        .scroller_width(SCROLLBAR_WIDTH)
}

/// Narrow scrollbar for compact device-face columns; keeps its own gutter.
pub fn compact_scrollbar() -> iced::widget::scrollable::Scrollbar {
    iced::widget::scrollable::Scrollbar::new()
        .width(2)
        .scroller_width(2)
        .spacing(2)
}

/// Section body: shared inset and neutral Detail View surface.
pub fn panel<'a, M: 'a>(theme: Theme, content: impl Into<Element<'a, M>>) -> Container<'a, M> {
    container(content)
        .padding(PANEL_INSET)
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(theme.detail_view_background.into()),
            text_color: Some(theme.control_foreground),
            ..Default::default()
        })
}

/// Equal-width columns for Position/Length, Action A/B and other peer controls.
pub fn pair<'a, M: 'a>(
    left: impl Into<Element<'a, M>>,
    right: impl Into<Element<'a, M>>,
) -> Row<'a, M> {
    row![
        container(left).width(Length::Fill),
        container(right).width(Length::Fill)
    ]
    .spacing(CONTROL_GAP)
    .align_y(alignment::Vertical::Top)
}

/// Latched rectangular toggle. Disabled stays subdued even if its saved value is on.
pub fn toggle<'a, M: Clone + 'a>(
    theme: &Theme,
    label: impl text::IntoFragment<'a>,
    on: bool,
) -> Button<'a, M> {
    let kind = control::Toggle {
        label: String::new(),
    };
    let state = State {
        lit: if on {
            control::Lit::On
        } else {
            control::Lit::Off
        },
        ..State::default()
    };
    button(control_widgets::toggle_label(label, false))
        .height(CONTROL_HEIGHT)
        .padding([2, 4])
        .style(control_widgets::toggle_style(Looks::of(
            &kind, theme, state,
        )))
}

/// Numeric field shares the existing draft/focus/error handling and aligns values right.
// Bars.beats.sixteenths fields arrive with the clip view; parsing remains outside style.
#[allow(dead_code)]
pub fn numeric<'a, M: Clone + 'a>(
    theme: &Theme,
    placeholder: &str,
    value: &str,
) -> crate::control::text_field::TextField<'a, M> {
    super::input(theme, placeholder, value).align_x(alignment::Horizontal::Right)
}

/// Boxed picker and menu, `width` wide, with matching field typography and padding and the one
/// chooser arrow (`control::arrow`).
pub fn dropdown<'a, T, L, M>(
    theme: &Theme,
    options: L,
    selected: Option<T>,
    width: impl Into<iced::Length>,
    on_select: impl Fn(T) -> M + 'a,
) -> iced::Element<'a, M>
where
    T: ToString + PartialEq + Clone + 'a,
    L: std::borrow::Borrow<[T]> + 'a,
    M: Clone + 'a,
{
    let width = width.into();
    let looks = Looks::of(&control::Dropdown, theme, State::default());
    let ink = looks.arrow_ink(true);
    control::arrow::over(
        control_widgets::picker(looks, options, selected, on_select).width(width),
        width,
        theme.pixels,
        ink,
    )
}

/// Vertical logical pixels per musical segment step, matching the former duration handle.
pub(crate) const TIME_DRAG_STEP: f32 = 6.0;

/// Number field drag: vertical logical pixels per keyboard-sized step (Shift makes the step
/// four times finer), and how far the pointer travels before a press counts as a drag, so a
/// click that wobbles still selects the value for typing. Chosen by feel, not measured in Live.
pub(crate) const NUMBER_DRAG_STEP: f32 = 2.0;
pub(crate) const NUMBER_DRAG_DEAD_ZONE: f32 = 3.0;

/// Activity indicator and Settings pane geometry in logical pixels.
pub(crate) const ACTIVITY_DOT_SIZE: f32 = 8.0;
pub(crate) const SETTINGS_PANE_WIDTH: f32 = 460.0;
pub(crate) const SETTINGS_PANE_HEIGHT: f32 = 320.0;
/// The Remote column of the MIDI tab: its toggles, on a `CONTROL_HEIGHT` row at the right inset.
pub(crate) const SETTINGS_REMOTE_WIDTH: f32 = 44.0;

/// Live nested Session headers step once per visible ancestor (logical units).
pub const GROUP_HEADER_STEP: f32 = 6.0;
pub const FOLD_RADIUS: f32 = 6.5;
pub const FOLD_STROKE: f32 = 1.0;

#[cfg(test)]
mod tests {
    use super::*;

    /// The 2026-11-02 size tokens named these without changing a pixel; a new value here is
    /// a look change, not a refactor.
    #[test]
    fn named_sizes_keep_the_values_they_replaced() {
        assert_eq!((TEXT_SIZE, HEADER_SIZE), (11, 12));
        assert_eq!(
            (COMPACT_TEXT_SIZE, HEADING_TEXT_SIZE, NOTE_TEXT_SIZE),
            (10, 10, 9)
        );
        assert_eq!((STRIP_INSET, DEVICE_BODY_INSET), (4.0, 4.0));
        assert_eq!((MENU_ROW_HEIGHT, INLINE_ROW_HEIGHT), (20.0, 22.0));
        assert_eq!(
            (
                MENU_CHECK_INSET,
                MENU_LABEL_INSET,
                MENU_SHORTCUT_INSET,
                MENU_SEPARATOR_HEIGHT,
                MENU_FRAME,
                MENU_LEAD_WIDTH
            ),
            (4.0, 15.0, 8.0, 9.0, 1.0, 14.0)
        );
        assert_eq!((DEVICE_TITLE_INSET, DEVICE_TITLE_SPACING), (6.0, 6.0));
        assert_eq!(
            (DEVICE_ACTIVATOR_SIZE, DEVICE_DISCLOSURE_SIZE),
            (12.0, 20.0)
        );
        assert_eq!(INFO_VIEW_WIDTH, 220.0);
    }
}
