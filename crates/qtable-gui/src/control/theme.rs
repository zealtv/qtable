//! Named colour tokens every control reads for every state. Swapping the `Theme` value
//! reskins all controls; clip and track colours stay project data.
use iced::Color;

const fn rgb(red: u8, green: u8, blue: u8) -> Color {
    Color::from_rgb(
        red as f32 / 255.0,
        green as f32 / 255.0,
        blue as f32 / 255.0,
    )
}

/// Declares the theme once, as the plain struct it is, and keeps the names of its tokens beside
/// it: what walks them all (the tests here, a theme file to come) can't miss one.
macro_rules! tokens {
    ($(#[$about:meta])* pub(crate) struct Theme { $($(#[$role:meta])* pub $token:ident: Color,)* }) => {
        $(#[$about])*
        pub(crate) struct Theme {
            $($(#[$role])* pub $token: Color,)*
            /// Not a colour, and the same in every theme: how a point falls on the screen's pixels. It goes
            /// where the colours go, so every view has it, and a drawing kept for one is drawn again.
            pub pixels: super::pixels::Pixels,
        }

        #[cfg(any(test, feature = "dev-hooks"))]
        impl Theme {
            /// Every token's name, in the order declared.
            #[cfg(test)]
            pub(crate) const NAMES: &[&str] = &[$(stringify!($token)),*];

            /// A theme whose every token is what `colour` gives for its name.
            pub(crate) fn from_names(mut colour: impl FnMut(&'static str) -> Color) -> Self {
                Self {
                    $($token: colour(stringify!($token)),)*
                    pixels: super::pixels::Pixels::UNFITTED,
                }
            }

            /// The token of that name.
            pub(crate) fn token(&self, name: &str) -> Option<Color> {
                match name {
                    $(stringify!($token) => Some(self.$token),)*
                    _ => None,
                }
            }
        }
    };
}

tokens! {
    /// The one table of a theme's colours. A role of Live's is named after its key in Live 12's theme
    /// files (`.ask`) where that is known.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub(crate) struct Theme {
        // Live's roles: a theme gives Live's own value for each.
        pub surface_background: Color,
        pub detail_view_background: Color,
        pub surface_highlight: Color,
        /// SurfaceArea: a track's body behind its slots, and the region surface.
        pub surface_area: Color,
        /// Desktop (also ClipBorder, SceneContrast): the Session grid's gaps.
        pub desktop: Color,
        pub control_background: Color,
        pub display_background: Color,
        /// TransportOffBackground / TransportSelectionBackground from the retained .ask.
        pub transport_off_background: Color,
        pub transport_selection_background: Color,
        /// ControlSelectionFrame; the numeric Chrome adapter uses this lighter role on press.
        pub control_selection_frame: Color,
        pub control_contrast_frame: Color,
        /// ControlForeground and ControlOffForeground share one value in the retained theme.
        pub control_foreground: Color,
        pub control_on_foreground: Color,
        /// Control On (Inactive), `live_control_zombie`: a lit toggle in an inactive device.
        pub control_on_inactive: Color,
        pub text_disabled: Color,
        /// Control On Variant, `live_value_arc`: a Dial's value arc.
        pub value_arc: Color,
        /// Control Range On (Inactive), `live_value_arc_zombie`: the arc or bar of a control that is
        /// inactive or doesn't apply.
        pub value_arc_inactive: Color,
        /// Slider Range Value, `live_value_bar`: a Slider's value bar.
        pub value_bar: Color,
        /// What a modulator moves: its wave, and the band and the line on a control's bar. Nothing else takes it.
        pub modulation: Color,
        /// ChosenDefault / ViewControlOn: an enabled toggle.
        pub chosen_default: Color,
        /// ChosenRecord; the red phase of numeric typing, not an invalid-value colour.
        pub chosen_record: Color,
        pub chosen_play: Color,
        pub chosen_alert: Color,
        /// A lit Solo switch.
        pub chosen_alternative: Color,
        pub alert: Color,
        /// SearchIndication: the retained theme's yellow hint, used for status notices.
        pub search_indication: Color,
        pub selection_background: Color,
        /// AutomationColor: an envelope that follows its clip, and its lane's dot.
        pub automation_color: Color,
        /// The same red as text: what an envelope drives, named beside its lane.
        pub automation_ink: Color,
        /// AutomationMouseOver: the hovered segment of an envelope and its two points. Live 12 draws
        /// it near-white in the curve's hue (its teal line (16, 139, 153) hovers as (148, 253, 252),
        /// sampled from a recording, 2026-10-27), so this lightens AutomationColor the same way.
        pub automation_mouse_over: Color,
        /// AutomationDisabled: an envelope whose argument a manual change has overridden.
        pub automation_disabled: Color,
        /// MeterBackground: a meter's well, dark in both themes.
        pub meter_background: Color,
        /// OrangeVuMeter: MIDI-style OSC activity.
        pub orange_vu_meter: Color,
        /// ClipText: ink on a light clip colour.
        pub clip_text: Color,
        /// DeactivatedClipHeader: a deactivated clip's body (Clip Activator off), a translucent grey
        /// drawn over the slot.
        pub deactivated_clip: Color,
        /// DeactivatedClipHeaderForeground: a deactivated clip's name.
        pub deactivated_clip_foreground: Color,
        /// LearnMidi: the blue Map Mode lays over controls a MIDI controller can drive.
        pub learn_midi: Color,
        /// Live .ask LearnKey.
        pub learn_key: Color,

        // qtable's own, which no key of Live's gives.
        /// The light ink of the washes that lift what lies under them, and the dark one of those that sink it:
        /// see `Theme::row_tint` and its neighbours for how strong each is.
        pub wash_ink: Color,
        pub shade_ink: Color,
        /// The ground of a field, a readout, a dropdown and a line of text on a display's place. Live's own
        /// role for it, `display_background`, stays dark in Light, where dark ink would read at 2.8 to 1.
        pub field_background: Color,
        /// A label that is quiet, not disabled: Output, Path, Track Delay, a heading, a hint. `text_disabled`
        /// is for what doesn't work now, and for a placeholder.
        pub label_ink: Color,
        /// Quiet words on a ground that stays mid-dark in Light: the Session's hints, a display's figures.
        pub surface_hint: Color,
        /// The thin frame of what Dark draws flat: a mark in a clip's colour, a button, a field at rest. Dark
        /// has none, which is a colour with no opacity: see `Theme::framed`.
        pub mark_frame: Color,
        // Grounds and lines that Dark draws in one of Live's greys, and whose step from what lies beside
        // them Light's value of that role doesn't keep.
        /// The window behind the regions.
        pub window_background: Color,
        /// The control bar's ground.
        pub bar_background: Color,
        /// The status bar's ground, and that of a message on it that is neither a notice nor an error.
        pub status_background: Color,
        /// A mixer strip's ground; a selected one is `surface_highlight`, lighter in both themes.
        pub strip_background: Color,
        /// The Settings pane's title strip.
        pub pane_title_background: Color,
        /// The frame of the region the keys go to.
        pub region_focus: Color,
        /// The square behind a slot's stop button, and an empty tile of a scene's thumbnail.
        pub slot_well: Color,
        /// Every other lane of the clip editor, and an envelope's room: a small step from the Detail View's ground.
        pub lane_alternate: Color,
        /// The clip editor's grid lines, and its rules between lanes and at the bars.
        pub lane_grid: Color,
        pub lane_rule: Color,
        /// The box round one value of a message, on a field's ground.
        pub value_box: Color,
        /// `chosen_alert` as text, and as the frame of a field that refused its draft or a pad whose hit failed.
        pub alert_ink: Color,
        /// The notice yellow as text and as the load bar of an Output that is deferring sends.
        pub notice_ink: Color,
        /// The mark of an edit not applied yet, and the frame of the button that waits to apply it.
        pub edit_ink: Color,
        /// The meters' orange as text: a Monitor's line whose arguments have just changed.
        pub activity_ink: Color,
        /// The selection where it is a word, a thin edge or a small mark on a panel, not a fill.
        pub selection_ink: Color,
        /// The dot of a value that a point gives, in its box.
        pub value_ink: Color,
        /// The letters typed so far, in the name a completion offers.
        pub match_ink: Color,
        /// What is written on a pad while `pad_hit` fills it.
        pub pad_hit_ink: Color,
        /// Over the field's ground under the step a playing row has reached.
        pub step_wash: Color,
        /// A cell of the load bar that is not lit: the quiet end, near the strip it stands on.
        pub load_well: Color,
        /// The line that shows where a dragged track will land, across headers, slots and strips.
        pub drop_line: Color,
        /// A number of the control bar while it is pressed.
        pub chrome_pressed: Color,
        /// An empty slot's box, one step above `surface_area`.
        pub slot_background: Color,
        /// The launch area behind a playing or follow-queued clip's icon.
        pub launch_active: Color,
        /// A Stop button whose track has a stop pending.
        pub stop_pending: Color,
        /// The Session status row's cell fill and border.
        pub status_row_background: Color,
        pub status_row_border: Color,
        /// The drag strip between panels.
        pub divider: Color,
        /// The rule that opens each strip row, darker than the panel.
        pub row_rule: Color,
        /// The thin line between the parts of the line at a device's foot.
        pub foot_divider: Color,
        /// The device chain behind the device bodies, darker than them as in Live. Live 12
        /// (sampled 2026-10-15) draws its gaps at rgb 47 behind rgb 67 bodies; Dark keeps that ratio on
        /// its own rgb 62.
        pub chain_background: Color,
        /// qtable title strips: one clear step above the device body.
        pub device_title_background: Color,
        /// Something raised that is pressed to send (a pad, and the chosen value of a switch
        /// above one), the light along its top edge, and its ink.
        pub pad_background: Color,
        pub pad_light: Color,
        pub pad_foreground: Color,
        /// A pad's name and burst, and its fill for the moment after a hit.
        pub pad_name: Color,
        pub pad_hit: Color,
        /// The outline of a destination's pip, which keeps a dark one (Main) visible.
        pub pip_outline: Color,
        /// Mid ink for a path's immediate parent.
        pub path_parent: Color,
        /// The focus stroke's ink: Live's slider corner brackets, grey 183 in the 2026-10-16
        /// capture.
        pub focus_stroke: Color,
        /// The observed white phase of a numeric caret; Live's .ask has no caret-white key.
        pub numeric_cursor: Color,
        /// A selection whose region lacks focus.
        pub selection_inactive: Color,
        /// A group or row with no single owning colour (rgb 179 as written, not
        /// merged into `control_foreground` 181).
        pub neutral: Color,
        /// The event timeline's selected lane, lighter than both row shades.
        pub lane_selected: Color,
        /// A loop brace's inward end triangles (Live draws them grey on an outlined
        /// brace; qtable fills its brace with the role ink, so these are dark).
        pub brace_end_mark: Color,
        /// The outline of the room a points display draws, clear on `display_background`.
        pub display_outline: Color,
        /// The guides a points display draws for the values its controls show (a
        /// cross, a ring), clear of the points and their discs, and a guide's mark while it is dragged.
        pub display_guide: Color,
        pub display_held: Color,
        /// The handle of a pad and the lines through it, on `field_background`; and the same while a
        /// hand holds it.
        pub well_guide: Color,
        pub well_held: Color,
        /// The flash on a Triggers list's scrollbar where a row was just fired.
        pub fired_row: Color,
        pub fader_well: Color,
        pub fader_edge: Color,
        pub fader_handle: Color,
        /// Fader centre line, tick marks and level mark (qtable choices, sampled from Live's fader).
        pub fader_centre: Color,
        pub fader_tick_major: Color,
        pub fader_tick_minor: Color,
        pub fader_mark: Color,
        /// Ink on a dark clip colour or a lit chooser.
        pub clip_text_light: Color,
        /// The words on a mapped control in Map Mode, over the mode's own blue or orange.
        pub map_label: Color,
        /// The same in Key Map Mode, over its orange, which is much lighter than the blue.
        pub key_label: Color,
    }
}

impl Theme {
    /// The washes over the selected row and column of the Session grid. All five washes are one of the
    /// theme's two wash inks at a strength chosen by eye.
    pub(crate) fn row_tint(&self) -> Color {
        faded(self.wash_ink, 0.10)
    }

    pub(crate) fn column_tint(&self) -> Color {
        faded(self.wash_ink, 0.08)
    }

    /// The lift under a launch button the pointer is over, and under one that is pressed.
    pub(crate) fn press_wash(&self) -> Color {
        faded(self.wash_ink, 0.14)
    }

    pub(crate) fn press_wash_pressed(&self) -> Color {
        faded(self.wash_ink, 0.32)
    }

    /// The wash over every other time band in the clip editor, after Live's alternating bar shading. It
    /// darkens the alternate lanes beneath it, so lanes and bands read together as four greys in a check
    /// (2026-12-16).
    pub(crate) fn time_band(&self) -> Color {
        faded(self.shade_ink, 0.13)
    }

    /// The frame of something drawn flat in `flat`: the theme's `mark_frame`, or `flat` itself in a theme
    /// that has none.
    pub(crate) fn framed(&self, flat: Color) -> Color {
        self.mark().unwrap_or(flat)
    }

    /// The frame round a mark in a clip's colour, in a theme that has one: many of the palette's colours come
    /// close to a light ground.
    pub(crate) fn mark(&self) -> Option<Color> {
        (self.mark_frame.a > 0.0).then_some(self.mark_frame)
    }

    /// The frame of a dropdown under the pointer: a step lighter than at rest, or, in a theme that frames
    /// what is flat, the ink, since a lighter frame would fade into its ground.
    pub(crate) fn hovered_frame(&self) -> Color {
        self.mark()
            .map_or(self.surface_highlight, |_| self.control_foreground)
    }

    /// The bar of a scene's pending follow action, on a scene cell filled with `fill`: a playing clip's
    /// white on a cell at rest, and what reads on any other.
    pub(crate) fn scene_progress(&self, fill: Color) -> Color {
        if fill == self.slot_background {
            self.clip_text_light
        } else {
            ink_on(self, fill)
        }
    }

    /// One colour for "an Output is deferring sends": the meter's fault cell and the Throughput
    /// row's load bar and rate. The status bar's notice yellow, chosen 2026-12-02 over the
    /// orange (`chosen_default`) the Throughput row used before: that orange sits within a few
    /// units of the sending ink (`orange_vu_meter`) and beside the dropped mark's red-orange, so
    /// a deferring Output read as busy or as failed rather than as waiting for room.
    pub(crate) fn deferring(&self) -> Color {
        self.search_indication
    }

    /// The colour of "a send was dropped": the error red-orange of the status bar.
    pub(crate) fn dropped(&self) -> Color {
        self.alert
    }
}

#[cfg(any(test, feature = "dev-hooks"))]
impl Theme {
    /// Loud colours, no two tokens alike and none of them Dark's, each at the strength it has in
    /// Dark: what still looks like Dark in a picture drawn with it was drawn past the theme.
    /// `turn` gives another such theme, so two pictures agree only where no token was read.
    pub(crate) fn sentinel(turn: usize) -> Self {
        let mut at = 0;
        Self::from_names(|name| {
            at += 1;
            // Steps with no factor shared with the 211 levels, so each channel runs through its
            // own order and all three together never repeat.
            let level = |step: usize| (22 + (at * step + turn * 97) % 211) as u8;
            Color {
                a: LIVE_DARK.token(name).map_or(1.0, |dark| dark.a),
                ..rgb(level(61), level(149), level(23))
            }
        })
    }
}

pub(crate) const LIVE_DARK: Theme = Theme {
    // Live's roles.
    surface_background: rgb(54, 54, 54),
    detail_view_background: rgb(62, 62, 62),
    surface_highlight: rgb(70, 70, 70),
    surface_area: rgb(36, 36, 36),
    desktop: rgb(42, 42, 42),
    control_background: rgb(30, 30, 30),
    display_background: rgb(24, 24, 24),
    transport_off_background: rgb(54, 54, 54),
    transport_selection_background: rgb(93, 93, 93),
    control_selection_frame: rgb(145, 145, 145),
    control_contrast_frame: rgb(17, 17, 17),
    control_foreground: rgb(181, 181, 181),
    control_on_foreground: rgb(7, 7, 7),
    control_on_inactive: rgb(117, 117, 117),
    text_disabled: rgb(117, 117, 117),
    value_arc: rgb(3, 195, 213),
    value_arc_inactive: rgb(117, 117, 117),
    value_bar: rgb(0, 115, 131),
    modulation: rgb(255, 171, 244),
    chosen_default: rgb(255, 173, 86),
    chosen_record: rgb(255, 85, 89),
    chosen_play: rgb(0, 211, 141),
    chosen_alert: rgb(231, 105, 66),
    chosen_alternative: rgb(3, 195, 213),
    alert: rgb(231, 105, 66),
    search_indication: rgb(236, 202, 109),
    selection_background: rgb(176, 221, 235),
    automation_color: rgb(255, 77, 71),
    automation_ink: rgb(255, 77, 71),
    automation_mouse_over: rgb(255, 210, 206),
    automation_disabled: rgb(100, 100, 100),
    meter_background: rgb(15, 15, 15),
    orange_vu_meter: rgb(255, 165, 25),
    clip_text: Color::BLACK,
    deactivated_clip: Color {
        a: 0xdf as f32 / 255.0,
        ..rgb(0x69, 0x69, 0x69)
    },
    deactivated_clip_foreground: rgb(0x2a, 0x2a, 0x2a),
    learn_midi: rgb(64, 52, 239),
    learn_key: rgb(255, 100, 0),
    // qtable's own.
    wash_ink: Color::WHITE,
    shade_ink: Color::BLACK,
    field_background: rgb(24, 24, 24),
    label_ink: rgb(117, 117, 117),
    surface_hint: rgb(117, 117, 117),
    mark_frame: Color::TRANSPARENT,
    window_background: rgb(54, 54, 54),
    bar_background: rgb(36, 36, 36),
    status_background: rgb(30, 30, 30),
    strip_background: rgb(62, 62, 62),
    pane_title_background: rgb(70, 70, 70),
    region_focus: rgb(181, 181, 181),
    slot_well: rgb(30, 30, 30),
    lane_alternate: rgb(54, 54, 54),
    lane_grid: rgb(70, 70, 70),
    lane_rule: rgb(30, 30, 30),
    value_box: rgb(36, 36, 36),
    alert_ink: rgb(231, 105, 66),
    notice_ink: rgb(236, 202, 109),
    edit_ink: rgb(255, 173, 86),
    activity_ink: rgb(255, 165, 25),
    selection_ink: rgb(176, 221, 235),
    value_ink: rgb(3, 195, 213),
    match_ink: rgb(0, 211, 141),
    pad_hit_ink: rgb(7, 7, 7),
    step_wash: Color {
        a: 0x24 as f32 / 255.0,
        ..Color::WHITE
    },
    load_well: rgb(24, 24, 24),
    chrome_pressed: rgb(145, 145, 145),
    drop_line: rgb(145, 145, 145),
    slot_background: rgb(48, 48, 48),
    launch_active: Color::BLACK,
    stop_pending: rgb(166, 56, 46),
    status_row_background: rgb(51, 51, 51),
    status_row_border: rgb(92, 92, 92),
    divider: rgb(16, 16, 16),
    row_rule: rgb(37, 37, 37),
    foot_divider: rgb(58, 58, 58),
    chain_background: rgb(43, 43, 43),
    device_title_background: rgb(86, 86, 86),
    pad_background: rgb(92, 92, 92),
    pad_light: rgb(110, 110, 110),
    pad_foreground: rgb(240, 240, 240),
    pad_name: rgb(226, 226, 226),
    pad_hit: rgb(228, 228, 228),
    pip_outline: rgb(166, 166, 166),
    path_parent: rgb(149, 149, 149),
    focus_stroke: rgb(183, 183, 183),
    numeric_cursor: Color::WHITE,
    selection_inactive: rgb(104, 125, 133),
    neutral: rgb(179, 179, 179),
    lane_selected: rgb(78, 78, 78),
    brace_end_mark: rgb(40, 40, 40),
    display_outline: rgb(84, 84, 84),
    display_guide: rgb(168, 168, 168),
    display_held: Color::WHITE,
    well_guide: rgb(168, 168, 168),
    well_held: Color::WHITE,
    fired_row: Color::WHITE,
    fader_well: rgb(15, 15, 15),
    fader_edge: rgb(34, 34, 34),
    fader_handle: rgb(216, 216, 216),
    fader_centre: rgb(64, 64, 64),
    fader_tick_major: rgb(134, 134, 134),
    fader_tick_minor: rgb(93, 93, 93),
    fader_mark: rgb(170, 170, 170),
    clip_text_light: Color::WHITE,
    map_label: Color::WHITE,
    key_label: Color::WHITE,
    pixels: super::pixels::Pixels::UNFITTED,
};

/// Light, after Live 12's Default Light Neutral Medium: its own value for each of Live's roles. The rest
/// were chosen by eye on 2026-12-27, over pictures of every view, so that what carries words or a state reads:
/// `contrast_tests` measures it, and names what it lets through. What is left out is as in Dark.
pub(crate) const LIVE_LIGHT: Theme = Theme {
    // Live's roles.
    surface_background: rgb(165, 165, 165),
    detail_view_background: rgb(198, 198, 198),
    surface_highlight: rgb(188, 188, 188),
    surface_area: rgb(110, 110, 110),
    desktop: rgb(129, 129, 129),
    control_background: rgb(207, 207, 207),
    display_background: rgb(91, 91, 91),
    transport_off_background: rgb(165, 165, 165),
    transport_selection_background: rgb(207, 207, 207),
    control_selection_frame: rgb(79, 79, 79),
    control_contrast_frame: rgb(79, 79, 79),
    control_foreground: rgb(18, 18, 18),
    control_on_foreground: rgb(18, 18, 18),
    control_on_inactive: rgb(241, 241, 241),
    text_disabled: rgb(110, 110, 110),
    value_arc: rgb(0, 238, 255),
    value_arc_inactive: rgb(241, 241, 241),
    value_bar: rgb(0, 202, 219),
    modulation: rgb(176, 1, 173),
    chosen_default: rgb(255, 185, 1),
    chosen_record: rgb(255, 89, 95),
    chosen_play: rgb(0, 250, 163),
    chosen_alert: rgb(255, 125, 67),
    chosen_alternative: rgb(0, 238, 255),
    alert: rgb(255, 125, 67),
    search_indication: rgb(255, 222, 114),
    selection_background: rgb(205, 248, 255),
    automation_color: rgb(234, 60, 60),
    automation_ink: rgb(190, 32, 34),
    automation_mouse_over: rgb(137, 26, 28),
    automation_disabled: rgb(89, 89, 89),
    meter_background: rgb(36, 36, 36),
    deactivated_clip: Color {
        a: 0xdf as f32 / 255.0,
        ..rgb(0x5b, 0x5b, 0x5b)
    },
    deactivated_clip_foreground: rgb(188, 188, 188),
    // qtable's own.
    field_background: rgb(223, 223, 223),
    label_ink: rgb(61, 61, 61),
    surface_hint: rgb(230, 230, 230),
    mark_frame: rgb(79, 79, 79),
    window_background: rgb(129, 129, 129),
    bar_background: rgb(165, 165, 165),
    status_background: rgb(129, 129, 129),
    strip_background: rgb(165, 165, 165),
    pane_title_background: rgb(165, 165, 165),
    region_focus: rgb(36, 36, 36),
    slot_well: rgb(148, 148, 148),
    lane_alternate: rgb(190, 190, 190),
    lane_grid: rgb(140, 140, 140),
    lane_rule: rgb(118, 118, 118),
    value_box: rgb(207, 207, 207),
    alert_ink: rgb(156, 38, 10),
    notice_ink: rgb(98, 70, 0),
    edit_ink: rgb(122, 74, 0),
    activity_ink: rgb(106, 37, 0),
    selection_ink: rgb(0, 92, 110),
    value_ink: rgb(0, 110, 124),
    match_ink: rgb(0, 117, 76),
    pad_hit_ink: rgb(255, 255, 255),
    step_wash: Color {
        a: 0x24 as f32 / 255.0,
        ..Color::BLACK
    },
    load_well: rgb(138, 138, 138),
    chrome_pressed: rgb(223, 223, 223),
    drop_line: rgb(18, 18, 18),
    slot_background: rgb(148, 148, 148),
    status_row_background: rgb(156, 156, 156),
    status_row_border: rgb(188, 188, 188),
    divider: rgb(110, 110, 110),
    row_rule: rgb(138, 138, 138),
    foot_divider: rgb(186, 186, 186),
    chain_background: rgb(130, 130, 130),
    device_title_background: rgb(165, 165, 165),
    pad_background: rgb(230, 230, 230),
    pad_light: rgb(255, 255, 255),
    pad_foreground: rgb(18, 18, 18),
    pad_name: rgb(18, 18, 18),
    pad_hit: rgb(61, 61, 61),
    pip_outline: rgb(79, 79, 79),
    path_parent: rgb(61, 61, 61),
    focus_stroke: rgb(61, 61, 61),
    numeric_cursor: rgb(18, 18, 18),
    selection_inactive: rgb(171, 198, 203),
    lane_selected: rgb(214, 214, 214),
    display_outline: rgb(138, 138, 138),
    display_guide: rgb(223, 223, 223),
    well_guide: rgb(61, 61, 61),
    well_held: rgb(18, 18, 18),
    fader_well: rgb(223, 223, 223),
    fader_edge: rgb(79, 79, 79),
    fader_handle: rgb(36, 36, 36),
    fader_centre: rgb(188, 188, 188),
    fader_tick_major: rgb(110, 110, 110),
    fader_tick_minor: rgb(165, 165, 165),
    fader_mark: rgb(79, 79, 79),
    key_label: rgb(18, 18, 18),
    ..LIVE_DARK
};

fn luminance(c: Color) -> f32 {
    fn linear(value: f32) -> f32 {
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b)
}

/// How far apart two colours read: 1 is not at all, 21 is black on white.
#[cfg(test)]
pub(crate) fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `colour` at `strength` (0 to 1) of its own opacity.
pub(crate) fn faded(colour: Color, strength: f32) -> Color {
    Color {
        a: colour.a * strength,
        ..colour
    }
}

/// `colour` with `keep` (0 to 1) of its light, opaque: the darker part of a clip's own colour, or a well
/// that has gone dark.
pub(crate) fn shade(colour: Color, keep: f32) -> Color {
    Color::from_rgb(colour.r * keep, colour.g * keep, colour.b * keep)
}

/// `colour` moved `amount` (0 to 1) of the way to white, opaque: a mark's brighter peak.
pub(crate) fn tint(colour: Color, amount: f32) -> Color {
    blend(colour, Color::WHITE, amount)
}

/// A colour a person picked, each of its parts from 0 to 1. It is data, and the same in every theme.
pub(crate) fn picked([red, green, blue]: [f64; 3]) -> Color {
    Color::from_rgb(red as f32, green as f32, blue as f32)
}

/// What is drawn over picked colours, light and dark, the same in every theme as they are.
pub(crate) const OVER_COLOUR: [Color; 2] = [Color::WHITE, Color::BLACK];
/// The two greys of the board that a colour with alpha shows through itself.
pub(crate) const BOARD: [Color; 2] = [
    Color::from_rgb8(0x9a, 0x9a, 0x9a),
    Color::from_rgb8(0x5a, 0x5a, 0x5a),
];

/// `ink` moved by `part` of the way that leads from `from` to `to`, alpha too: where a fade goes on to.
pub(crate) fn led(ink: Color, [from, to]: [Color; 2], part: f32) -> Color {
    let go = |at: f32, from: f32, to: f32| (at + (to - from) * part).clamp(0.0, 1.0);
    Color {
        r: go(ink.r, from.r, to.r),
        g: go(ink.g, from.g, to.g),
        b: go(ink.b, from.b, to.b),
        a: go(ink.a, from.a, to.a),
    }
}

/// `from` moved `amount` (0 to 1) of the way to `to`, opaque: how an activity light, and a row
/// that just changed, fade between their rest and lit inks.
pub(crate) fn blend(from: Color, to: Color, amount: f32) -> Color {
    let amount = amount.clamp(0.0, 1.0);
    if amount == 1.0 {
        // The sum below can miss it by a rounding.
        return Color { a: 1.0, ..to };
    }
    Color {
        r: from.r + (to.r - from.r) * amount,
        g: from.g + (to.g - from.g) * amount,
        b: from.b + (to.b - from.b) * amount,
        a: 1.0,
    }
}

/// The theme's dark or light clip text, whichever stands out more on `ground`. Keeps coloured headers
/// and clips readable, including old black colours.
pub(crate) fn ink_on(theme: &Theme, ground: Color) -> Color {
    let light = luminance(ground) + 0.05;
    if light / (luminance(theme.clip_text) + 0.05)
        >= (luminance(theme.clip_text_light) + 0.05) / light
    {
        theme.clip_text
    } else {
        theme.clip_text_light
    }
}

#[cfg(test)]
mod contrast_tests;
#[cfg(test)]
mod fence_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// Dark as it was on 2026-12-27, before the theme's code was tidied: red, green, blue, alpha. Five that
    /// were written as fractions, and the pip's outline, stand here as the 8-bit level each drew as.
    const FROZEN_DARK: &[(&str, [f32; 4])] = &[
        (
            "surface_background",
            [0.21176471, 0.21176471, 0.21176471, 1.0],
        ),
        (
            "detail_view_background",
            [0.24313726, 0.24313726, 0.24313726, 1.0],
        ),
        (
            "surface_highlight",
            [0.27450982, 0.27450982, 0.27450982, 1.0],
        ),
        (
            "device_title_background",
            [0.3372549, 0.3372549, 0.3372549, 1.0],
        ),
        (
            "control_background",
            [0.11764706, 0.11764706, 0.11764706, 1.0],
        ),
        ("pad_background", [0.36078432, 0.36078432, 0.36078432, 1.0]),
        ("pad_light", [0.43137255, 0.43137255, 0.43137255, 1.0]),
        ("pad_foreground", [0.9411765, 0.9411765, 0.9411765, 1.0]),
        ("pad_name", [0.8862745, 0.8862745, 0.8862745, 1.0]),
        ("pad_hit", [0.89411765, 0.89411765, 0.89411765, 1.0]),
        (
            "display_background",
            [0.09411765, 0.09411765, 0.09411765, 1.0],
        ),
        ("display_outline", [0.32941177, 0.32941177, 0.32941177, 1.0]),
        ("display_guide", [0.65882355, 0.65882355, 0.65882355, 1.0]),
        ("display_held", [1.0, 1.0, 1.0, 1.0]),
        ("well_guide", [0.65882355, 0.65882355, 0.65882355, 1.0]),
        ("well_held", [1.0, 1.0, 1.0, 1.0]),
        ("foot_divider", [0.22745098, 0.22745098, 0.22745098, 1.0]),
        (
            "transport_off_background",
            [0.21176471, 0.21176471, 0.21176471, 1.0],
        ),
        (
            "transport_selection_background",
            [0.3647059, 0.3647059, 0.3647059, 1.0],
        ),
        (
            "control_selection_frame",
            [0.5686275, 0.5686275, 0.5686275, 1.0],
        ),
        ("numeric_cursor", [1.0, 1.0, 1.0, 1.0]),
        ("chosen_record", [1.0, 0.33333334, 0.34901962, 1.0]),
        (
            "control_contrast_frame",
            [0.06666667, 0.06666667, 0.06666667, 1.0],
        ),
        (
            "control_foreground",
            [0.70980394, 0.70980394, 0.70980394, 1.0],
        ),
        ("text_disabled", [0.45882353, 0.45882353, 0.45882353, 1.0]),
        ("path_parent", [0.58431375, 0.58431375, 0.58431375, 1.0]),
        ("chosen_default", [1.0, 0.6784314, 0.3372549, 1.0]),
        (
            "control_on_foreground",
            [0.02745098, 0.02745098, 0.02745098, 1.0],
        ),
        (
            "control_on_inactive",
            [0.45882353, 0.45882353, 0.45882353, 1.0],
        ),
        ("value_arc", [0.011764706, 0.7647059, 0.8352941, 1.0]),
        (
            "value_arc_inactive",
            [0.45882353, 0.45882353, 0.45882353, 1.0],
        ),
        ("value_bar", [0.0, 0.4509804, 0.5137255, 1.0]),
        ("modulation", [1.0, 0.67058825, 0.95686275, 1.0]),
        (
            "selection_background",
            [0.6901961, 0.8666667, 0.92156863, 1.0],
        ),
        ("chosen_play", [0.0, 0.827451, 0.5529412, 1.0]),
        ("chosen_alert", [0.90588236, 0.4117647, 0.25882354, 1.0]),
        ("alert", [0.90588236, 0.4117647, 0.25882354, 1.0]),
        ("search_indication", [0.9254902, 0.7921569, 0.42745098, 1.0]),
        (
            "chosen_alternative",
            [0.011764706, 0.7647059, 0.8352941, 1.0],
        ),
        ("orange_vu_meter", [1.0, 0.64705884, 0.09803922, 1.0]),
        ("learn_midi", [0.2509804, 0.20392157, 0.9372549, 1.0]),
        ("learn_key", [1.0, 0.39215687, 0.0, 1.0]),
        ("focus_stroke", [0.7176471, 0.7176471, 0.7176471, 1.0]),
        ("fader_well", [0.05882353, 0.05882353, 0.05882353, 1.0]),
        ("fader_edge", [0.13333334, 0.13333334, 0.13333334, 1.0]),
        ("fader_handle", [0.84705883, 0.84705883, 0.84705883, 1.0]),
        ("fader_centre", [0.2509804, 0.2509804, 0.2509804, 1.0]),
        ("fader_tick_major", [0.5254902, 0.5254902, 0.5254902, 1.0]),
        ("fader_tick_minor", [0.3647059, 0.3647059, 0.3647059, 1.0]),
        ("fader_mark", [0.6666667, 0.6666667, 0.6666667, 1.0]),
        ("surface_area", [0.14117648, 0.14117648, 0.14117648, 1.0]),
        ("desktop", [0.16470589, 0.16470589, 0.16470589, 1.0]),
        ("slot_background", [0.1882353, 0.1882353, 0.1882353, 1.0]),
        ("launch_active", [0.0, 0.0, 0.0, 1.0]),
        ("row_tint", [1.0, 1.0, 1.0, 0.1]),
        ("column_tint", [1.0, 1.0, 1.0, 0.08]),
        ("press_wash", [1.0, 1.0, 1.0, 0.14]),
        ("press_wash_pressed", [1.0, 1.0, 1.0, 0.32]),
        ("status_row_background", [0.2, 0.2, 0.2, 1.0]),
        (
            "status_row_border",
            [0.36078432, 0.36078432, 0.36078432, 1.0],
        ),
        ("stop_pending", [0.6509804, 0.21960784, 0.18039216, 1.0]),
        ("divider", [0.0627451, 0.0627451, 0.0627451, 1.0]),
        ("lane_selected", [0.30588236, 0.30588236, 0.30588236, 1.0]),
        ("time_band", [0.0, 0.0, 0.0, 0.13]),
        ("automation_color", [1.0, 0.3019608, 0.2784314, 1.0]),
        ("automation_mouse_over", [1.0, 0.8235294, 0.80784315, 1.0]),
        ("brace_end_mark", [0.15686275, 0.15686275, 0.15686275, 1.0]),
        (
            "automation_disabled",
            [0.39215687, 0.39215687, 0.39215687, 1.0],
        ),
        (
            "selection_inactive",
            [0.40784314, 0.49019608, 0.52156866, 1.0],
        ),
        ("clip_text", [0.0, 0.0, 0.0, 1.0]),
        ("clip_text_light", [1.0, 1.0, 1.0, 1.0]),
        (
            "deactivated_clip",
            [0.4117647, 0.4117647, 0.4117647, 0.8745098],
        ),
        (
            "deactivated_clip_foreground",
            [0.16470589, 0.16470589, 0.16470589, 1.0],
        ),
        (
            "chain_background",
            [0.16862746, 0.16862746, 0.16862746, 1.0],
        ),
        ("row_rule", [0.14509805, 0.14509805, 0.14509805, 1.0]),
        ("neutral", [0.7019608, 0.7019608, 0.7019608, 1.0]),
        // The inks the washes were written in, and three colours that stood in their widgets.
        ("wash_ink", [1.0, 1.0, 1.0, 1.0]),
        ("shade_ink", [0.0, 0.0, 0.0, 1.0]),
        ("pip_outline", [0.6509804, 0.6509804, 0.6509804, 1.0]),
        ("fired_row", [1.0, 1.0, 1.0, 1.0]),
        // Uses split off on 2026-12-27, each with the value it was drawn in until then.
        (
            "meter_background",
            [0.05882353, 0.05882353, 0.05882353, 1.0],
        ),
        (
            "field_background",
            [0.09411765, 0.09411765, 0.09411765, 1.0],
        ),
        ("label_ink", [0.45882353, 0.45882353, 0.45882353, 1.0]),
        ("surface_hint", [0.45882353, 0.45882353, 0.45882353, 1.0]),
        ("mark_frame", [0.0, 0.0, 0.0, 0.0]),
        ("alert_ink", [0.90588236, 0.4117647, 0.25882354, 1.0]),
        ("notice_ink", [0.9254902, 0.7921569, 0.42745098, 1.0]),
        ("edit_ink", [1.0, 0.6784314, 0.3372549, 1.0]),
        ("activity_ink", [1.0, 0.64705884, 0.09803922, 1.0]),
        ("selection_ink", [0.6901961, 0.8666667, 0.92156863, 1.0]),
        ("value_ink", [0.011764706, 0.7647059, 0.8352941, 1.0]),
        ("match_ink", [0.0, 0.827451, 0.5529412, 1.0]),
        ("pad_hit_ink", [0.02745098, 0.02745098, 0.02745098, 1.0]),
        ("step_wash", [1.0, 1.0, 1.0, 0.14117648]),
        ("load_well", [0.09411765, 0.09411765, 0.09411765, 1.0]),
        ("chrome_pressed", [0.5686275, 0.5686275, 0.5686275, 1.0]),
        ("automation_ink", [1.0, 0.3019608, 0.2784314, 1.0]),
        (
            "window_background",
            [0.21176471, 0.21176471, 0.21176471, 1.0],
        ),
        ("bar_background", [0.14117648, 0.14117648, 0.14117648, 1.0]),
        (
            "status_background",
            [0.11764706, 0.11764706, 0.11764706, 1.0],
        ),
        (
            "strip_background",
            [0.24313726, 0.24313726, 0.24313726, 1.0],
        ),
        (
            "pane_title_background",
            [0.27450982, 0.27450982, 0.27450982, 1.0],
        ),
        ("region_focus", [0.70980394, 0.70980394, 0.70980394, 1.0]),
        ("slot_well", [0.11764706, 0.11764706, 0.11764706, 1.0]),
        ("lane_alternate", [0.21176471, 0.21176471, 0.21176471, 1.0]),
        ("lane_grid", [0.27450982, 0.27450982, 0.27450982, 1.0]),
        ("lane_rule", [0.11764706, 0.11764706, 0.11764706, 1.0]),
        ("value_box", [0.14117648, 0.14117648, 0.14117648, 1.0]),
        ("map_label", [1.0, 1.0, 1.0, 1.0]),
        ("key_label", [1.0, 1.0, 1.0, 1.0]),
        ("drop_line", [0.5686275, 0.5686275, 0.5686275, 1.0]),
    ];

    /// The washes, which are worked out from two inks.
    fn wash(name: &str) -> Color {
        match name {
            "row_tint" => LIVE_DARK.row_tint(),
            "column_tint" => LIVE_DARK.column_tint(),
            "press_wash" => LIVE_DARK.press_wash(),
            "press_wash_pressed" => LIVE_DARK.press_wash_pressed(),
            "time_band" => LIVE_DARK.time_band(),
            _ => panic!("no token or wash named {name}"),
        }
    }

    /// No rewrite of the table moves a colour of Dark by even a bit. A change meant for the eye
    /// changes the frozen copy too.
    #[test]
    fn dark_keeps_every_value_bit_for_bit() {
        for name in Theme::NAMES {
            assert!(FROZEN_DARK.iter().any(|(n, _)| n == name), "{name}");
        }
        for (name, frozen) in FROZEN_DARK {
            let now = LIVE_DARK.token(name).unwrap_or_else(|| wash(name));
            let bits = [now.r, now.g, now.b, now.a].map(f32::to_bits);
            assert_eq!(bits, frozen.map(f32::to_bits), "{name}: {now:?}");
        }
        assert_eq!(LIVE_DARK.token("no such token"), None);
    }

    #[test]
    fn every_value_of_dark_writes_as_a_hex_colour() {
        for name in Theme::NAMES {
            let value = LIVE_DARK.token(name).unwrap();
            let [r, g, b, a] = value.into_rgba8();
            let a = f32::from(a) / 255.0;
            assert_eq!(value, Color { a, ..rgb(r, g, b) }, "{name}");
        }
    }

    #[test]
    fn a_sentinel_theme_shares_no_colour_with_dark_or_another() {
        let solid = |c: Color| [c.r, c.g, c.b].map(f32::to_bits);
        let mut seen: Vec<_> = Theme::NAMES
            .iter()
            .map(|name| solid(LIVE_DARK.token(name).unwrap()))
            .collect();
        for turn in 0..2 {
            let theme = Theme::sentinel(turn);
            for name in Theme::NAMES {
                let colour = solid(theme.token(name).unwrap());
                assert!(!seen.contains(&colour), "{name} at {turn}");
                seen.push(colour);
            }
        }
    }

    /// Compares chrome and clip colours with Live 12's `Default Dark Neutral Medium.ask`. The file
    /// is Ableton's and isn't distributed with qtable, so the test reads it only where
    /// `QTABLE_LIVE_THEME_ASK` names a copy. With the variable unset the test skips and says
    /// so on stderr; with it set, a missing or empty file fails the test, so a wrong path
    /// can't pass silently.
    #[test]
    fn numeric_chrome_roles_match_the_retained_live_theme() {
        let Some(path) = std::env::var_os("QTABLE_LIVE_THEME_ASK") else {
            eprintln!("skipped: QTABLE_LIVE_THEME_ASK names no Live theme file");
            return;
        };
        let path = std::path::PathBuf::from(path);
        let source = std::fs::read_to_string(&path).unwrap_or_else(|error| {
            panic!(
                "QTABLE_LIVE_THEME_ASK is set to {}, which can't be read: {error}",
                path.display()
            )
        });
        assert!(
            !source.trim().is_empty(),
            "QTABLE_LIVE_THEME_ASK is set to {}, which is empty",
            path.display()
        );
        for (name, color) in [
            ("TransportOffBackground", LIVE_DARK.transport_off_background),
            (
                "TransportSelectionBackground",
                LIVE_DARK.transport_selection_background,
            ),
            ("ControlSelectionFrame", LIVE_DARK.control_selection_frame),
            ("ChosenRecord", LIVE_DARK.chosen_record),
            ("DeactivatedClipHeader", LIVE_DARK.deactivated_clip),
            (
                "DeactivatedClipHeaderForeground",
                LIVE_DARK.deactivated_clip_foreground,
            ),
        ] {
            let [r, g, b, a] = color.into_rgba8();
            let alpha = if a == 255 {
                String::new()
            } else {
                format!("{a:02x}")
            };
            let entry = format!("<{name} Value=\"#{r:02x}{g:02x}{b:02x}{alpha}\"");
            assert!(
                source.contains(&entry),
                "{name} must use its retained Live theme value"
            );
        }
    }

    #[test]
    fn kept_apart_values_stay_apart() {
        assert_ne!(LIVE_DARK.chain_background, LIVE_DARK.desktop);
        assert_ne!(LIVE_DARK.neutral, LIVE_DARK.control_foreground);
    }

    #[test]
    fn all_palette_swatches_and_legacy_black_have_readable_text() {
        use qtable_engine::model::LIVE_CLIP_PALETTE;
        for background in LIVE_CLIP_PALETTE
            .into_iter()
            .map(|c| Color::from_rgb8(c.red, c.green, c.blue))
            .chain([Color::BLACK])
        {
            let a = luminance(background);
            let b = luminance(ink_on(&LIVE_DARK, background));
            let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            assert!(contrast >= 4.5, "contrast {contrast} on {background:?}");
        }
        assert_eq!(ink_on(&LIVE_DARK, Color::BLACK), Color::WHITE);
        assert_eq!(ink_on(&LIVE_DARK, Color::WHITE), LIVE_DARK.clip_text);
    }

    #[test]
    fn colours_are_faded_shaded_and_tinted_channel_by_channel() {
        let clip = Color {
            a: 0.5,
            ..rgb(200, 100, 50)
        };
        assert_eq!(faded(clip, 0.5), Color { a: 0.25, ..clip });
        let kept = |c: f32| c * 0.7;
        let darker = Color::from_rgb(kept(clip.r), kept(clip.g), kept(clip.b));
        assert_eq!(shade(clip, 0.7), darker);
        assert_eq!(tint(clip, 0.0), Color { a: 1.0, ..clip });
        assert_eq!(tint(clip, 1.0), Color::WHITE);
    }

    #[test]
    fn the_ink_on_a_colour_is_one_of_the_themes_own() {
        let theme = Theme {
            clip_text: rgb(40, 0, 0),
            clip_text_light: rgb(255, 255, 200),
            ..LIVE_DARK
        };
        assert_eq!(ink_on(&theme, Color::WHITE), theme.clip_text);
        assert_eq!(ink_on(&theme, Color::BLACK), theme.clip_text_light);
    }

    /// The bar of a scene's pending follow action keeps a playing clip's white on a cell at rest, and turns dark
    /// on a selected one, where white is lost.
    #[test]
    fn a_scenes_progress_shows_on_a_cell_at_rest_and_a_selected_one() {
        for theme in [LIVE_DARK, LIVE_LIGHT] {
            let on = |fill| theme.scene_progress(fill);
            assert_eq!(on(theme.slot_background), theme.clip_text_light);
            assert_eq!(on(theme.selection_background), theme.clip_text);
        }
    }

    #[test]
    fn only_light_has_a_frame_for_marks() {
        assert_eq!(LIVE_DARK.mark(), None);
        assert_eq!(LIVE_DARK.framed(Color::WHITE), Color::WHITE);
        assert_eq!(LIVE_LIGHT.framed(Color::WHITE), LIVE_LIGHT.mark_frame);
    }
}
