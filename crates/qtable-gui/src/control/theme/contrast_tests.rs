//! Measures Light: every pair of tokens that carries words or a state, an ink on each ground it stands on.
//! 3 to 1 is the line. What falls under it stands in `UNDER` with its measure and the reason it stays.
use super::*;

/// An ink, or the colour of a state, and the grounds it is drawn on.
const PAIRS: &[(&str, &[&str])] = &[
    // Words.
    (
        "control_foreground",
        &[
            "surface_background",
            "detail_view_background",
            "surface_highlight",
            "control_background",
            "field_background",
            "transport_off_background",
            "transport_selection_background",
            "chrome_pressed",
            "bar_background",
            "status_background",
            "strip_background",
            "pane_title_background",
            "device_title_background",
            "value_box",
            "pad_background",
            "status_row_background",
            "slot_background",
            "lane_alternate",
            "lane_selected",
            "value_bar",
            "chosen_default",
            "control_on_inactive",
        ],
    ),
    (
        "control_on_foreground",
        &[
            "chosen_default",
            "chosen_play",
            "chosen_alternative",
            "control_on_inactive",
            "alert",
            "search_indication",
            "selection_background",
        ],
    ),
    (
        "label_ink",
        &[
            "surface_background",
            "detail_view_background",
            "surface_highlight",
            "control_background",
            "field_background",
            "strip_background",
            "status_row_background",
            "slot_background",
            "slot_well",
            "lane_alternate",
        ],
    ),
    (
        "surface_hint",
        &[
            "surface_area",
            "desktop",
            "chain_background",
            "display_background",
        ],
    ),
    (
        "text_disabled",
        &[
            "field_background",
            "control_background",
            "pad_background",
            "meter_background",
            "detail_view_background",
            "surface_background",
            "strip_background",
        ],
    ),
    (
        "path_parent",
        &[
            "field_background",
            "value_box",
            "detail_view_background",
            "pad_background",
        ],
    ),
    (
        "automation_ink",
        &["field_background", "detail_view_background"],
    ),
    ("match_ink", &["control_background", "surface_highlight"]),
    (
        "notice_ink",
        &["strip_background", "surface_highlight", "field_background"],
    ),
    (
        "activity_ink",
        &["detail_view_background", "surface_background"],
    ),
    ("pad_name", &["pad_background", "pad_light"]),
    ("pad_foreground", &["pad_background", "field_background"]),
    ("pad_hit_ink", &["pad_hit"]),
    (
        "clip_text",
        &[
            "slot_background",
            "surface_highlight",
            "selection_background",
            "selection_inactive",
        ],
    ),
    // Both words and a frame or a mark.
    (
        "alert_ink",
        &[
            // The frame at rest, whose place the refused one takes.
            "mark_frame",
            "field_background",
            "transport_off_background",
            "strip_background",
            "surface_highlight",
            "detail_view_background",
            "pad_background",
        ],
    ),
    ("edit_ink", &["field_background", "detail_view_background"]),
    (
        "selection_ink",
        &[
            "field_background",
            "value_box",
            "detail_view_background",
            "lane_alternate",
            "pad_background",
            // A selected value's own ground.
            "selection_background",
        ],
    ),
    (
        "value_ink",
        &["value_box", "selection_background", "field_background"],
    ),
    // Marks and frames that say how something stands.
    (
        "mark_frame",
        &[
            "field_background",
            "control_background",
            "detail_view_background",
            "strip_background",
        ],
    ),
    (
        "region_focus",
        &[
            "window_background",
            "surface_area",
            "surface_background",
            "detail_view_background",
        ],
    ),
    (
        "focus_stroke",
        &[
            "detail_view_background",
            "field_background",
            "pad_background",
        ],
    ),
    (
        "control_selection_frame",
        &["surface_background", "detail_view_background"],
    ),
    (
        "drop_line",
        &[
            "surface_area",
            "desktop",
            "slot_background",
            "strip_background",
        ],
    ),
    ("numeric_cursor", &["field_background"]),
    (
        "chosen_record",
        &["field_background", "transport_off_background"],
    ),
    ("chosen_default", &["field_background"]),
    ("chosen_play", &["launch_active", "slot_background"]),
    ("clip_text_light", &["slot_background"]),
    (
        "selection_background",
        &[
            "surface_area",
            "desktop",
            "chain_background",
            "slot_background",
            "surface_background",
        ],
    ),
    ("pad_hit", &["pad_background", "detail_view_background"]),
    ("pad_background", &["detail_view_background"]),
    (
        "value_arc",
        &["display_background", "detail_view_background"],
    ),
    (
        "value_arc_inactive",
        &["display_background", "detail_view_background"],
    ),
    ("value_bar", &["fader_well"]),
    (
        "modulation",
        &[
            "field_background",
            "fader_well",
            "value_bar",
            "value_box",
            // Round a dial's arc.
            "detail_view_background",
        ],
    ),
    ("display_guide", &["display_background"]),
    ("display_held", &["display_background"]),
    ("well_guide", &["field_background"]),
    ("well_held", &["field_background"]),
    ("orange_vu_meter", &["meter_background"]),
    ("search_indication", &["meter_background"]),
    ("alert", &["meter_background"]),
    (
        "automation_color",
        &["detail_view_background", "lane_alternate"],
    ),
    (
        "automation_mouse_over",
        &["detail_view_background", "lane_alternate"],
    ),
    (
        "automation_disabled",
        &["detail_view_background", "lane_alternate"],
    ),
];

const DISABLED: &str = "what doesn't work now, in Live's own grey for it";
const CURVE: &str = "Live's own red: a wide line and a dot, told by their hue";
const AREA: &str = "a whole row or strip, not a mark: its dark words read";
const PULSE: &str = "one end of the caret's pulse; the other is the ink's";

/// The pairs under the line: ink, ground, measure and reason.
const UNDER: &[(&str, &str, f32, &str)] = &[
    ("text_disabled", "detail_view_background", 3.0, DISABLED),
    ("text_disabled", "surface_background", 2.1, DISABLED),
    ("text_disabled", "strip_background", 2.1, DISABLED),
    (
        "alert_ink",
        "mark_frame",
        1.05,
        "the refused frame is twice as thick as the one at rest",
    ),
    ("chosen_record", "field_background", 2.3, PULSE),
    ("chosen_record", "transport_off_background", 1.25, PULSE),
    (
        "chosen_default",
        "field_background",
        1.3,
        "the frame of a field being typed in, as in Live; the caret says it too",
    ),
    (
        "chosen_play",
        "slot_background",
        2.2,
        "the triangle of the scene last launched, as the accepted picture has it: told by its hue from the \
         dark ones, and the clips that play have a dark ground of their own",
    ),
    ("selection_background", "slot_background", 2.7, AREA),
    ("selection_background", "surface_background", 2.2, AREA),
    (
        "pad_background",
        "detail_view_background",
        1.4,
        "an area with a frame of its own and dark words",
    ),
    (
        "value_arc",
        "detail_view_background",
        1.2,
        "Live's own arc: a wide stroke beside a dark needle, with the value under it",
    ),
    (
        "value_arc_inactive",
        "detail_view_background",
        1.5,
        "the same arc on a device that is off",
    ),
    (
        "value_bar",
        "fader_well",
        1.5,
        "Live's own bar: an area with the value written over it",
    ),
    ("automation_color", "detail_view_background", 2.4, CURVE),
    ("automation_color", "lane_alternate", 2.2, CURVE),
];

/// Tokens in no pair: a ground, line or wash that says nothing by itself.
const QUIET: &[&str] = &[
    // Given to iced as its palette's danger, which nothing here draws with.
    "chosen_alert",
    "control_contrast_frame",
    "learn_midi",
    "learn_key",
    "map_label",
    "key_label",
    "deactivated_clip",
    "deactivated_clip_foreground",
    "wash_ink",
    "shade_ink",
    "step_wash",
    "load_well",
    "lane_grid",
    "lane_rule",
    "stop_pending",
    "status_row_border",
    "divider",
    "row_rule",
    "foot_divider",
    "pip_outline",
    "neutral",
    "brace_end_mark",
    "display_outline",
    "fired_row",
    "fader_edge",
    "fader_handle",
    "fader_centre",
    "fader_tick_major",
    "fader_tick_minor",
    "fader_mark",
];

fn light(name: &str) -> Color {
    LIVE_LIGHT
        .token(name)
        .unwrap_or_else(|| panic!("no token {name}"))
}

/// What shows of `wash` drawn over `ground`.
fn over(wash: Color, ground: Color) -> Color {
    let solid = Color { a: 1.0, ..wash };
    blend(ground, solid, wash.a)
}

#[test]
fn light_reads_at_three_to_one_but_for_the_pairs_named_with_a_reason() {
    let mut wrong = vec![];
    for (ink, grounds) in PAIRS {
        for ground in *grounds {
            let measured = contrast(light(ink), light(ground));
            let let_through = UNDER.iter().find(|(i, g, ..)| i == ink && g == ground);
            match let_through {
                None if measured < 3.0 => wrong.push(format!("{ink} on {ground}: {measured:.2}")),
                // The list says what is so, and holds nothing that has since come to read.
                Some((_, _, said, _)) if measured >= 3.0 || (measured - said).abs() > 0.051 => {
                    wrong.push(format!("{ink} on {ground}: {measured:.2}, not {said}"));
                }
                _ => {}
            }
        }
    }
    for (ink, ground, ..) in UNDER {
        let paired = PAIRS.iter().any(|(i, g)| i == ink && g.contains(ground));
        assert!(paired, "{ink} on {ground} is no pair");
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A line of numbers that change as they are read takes more than the least, on each ground a Monitor has: the
/// device's and the left column's.
#[test]
fn a_line_that_just_changed_reads_at_four_and_a_half_to_one() {
    for (name, theme) in [("Dark", LIVE_DARK), ("Light", LIVE_LIGHT)] {
        for ground in [theme.detail_view_background, theme.surface_background] {
            for level in [0.0, 0.25, 0.5, 0.75, 1.0] {
                let ink = blend(theme.control_foreground, theme.activity_ink, level);
                let measured = contrast(ink, ground);
                assert!(measured >= 4.5, "{name}, {level}: {measured:.2}");
            }
        }
    }
}

#[test]
fn every_token_is_measured_or_named_as_one_that_says_nothing_by_itself() {
    for name in Theme::NAMES {
        let paired = PAIRS.iter().any(|(ink, g)| ink == name || g.contains(name));
        assert_ne!(paired, QUIET.contains(name), "{name}");
    }
}

/// What stands on a wash, which no pair of tokens shows.
#[test]
fn light_reads_through_its_washes() {
    let t = LIVE_LIGHT;
    let deactivated = over(t.deactivated_clip, t.slot_background);
    assert!(contrast(t.deactivated_clip_foreground, deactivated) >= 3.0);
    for ground in [t.field_background, t.control_background, t.slot_background] {
        // A mapped control in either Map Mode, whose label stands on the mode's colour.
        for (mode, label) in [(t.learn_midi, t.map_label), (t.learn_key, t.key_label)] {
            let washed = over(faded(mode, 0.85), ground);
            assert!(contrast(label, washed) >= 3.0, "{mode:?} on {ground:?}");
        }
    }
    for ground in [t.field_background, t.control_background] {
        // One nothing maps yet, whose own words show through.
        for mode in [t.learn_midi, t.learn_key] {
            let wash = faded(mode, 0.45);
            let words = over(wash, t.control_foreground);
            assert!(contrast(words, over(wash, ground)) >= 3.0, "{mode:?}");
        }
    }
}
