//! The ruler's numbers and short ticks, and the time bands, as Live 12 lays them out (observed
//! 2026-11-18 and 2026-12-16; the design picked 2026-12-16).
use super::*;
use crate::control::time_axis::{TimeAxis, Window};
use qtable_engine::model::region::Region;

const BAR: u64 = 3840;
const BEAT: u64 = 960;
const SIXTEENTH: u64 = 240;
const LEFT: f32 = 148.0;

fn axis_in(signature: TimeSignature, extent: u64, span: f32, window: Option<Window>) -> Axis {
    let extent = BeatTime(extent);
    Axis {
        theme: crate::control::LIVE_DARK,
        time: TimeAxis::zoomed(LEFT, span, extent, window),
        signature,
        grid: SIXTEENTH,
        markers: Region {
            start: BeatTime(0),
            end: extent,
            loop_start: BeatTime(0),
            loop_end: extent,
            looping: true,
        },
        colour: crate::control::LIVE_DARK.control_foreground,
        dragging: false,
    }
}

/// `bars` bars of 4/4 across `span` px, fitted or through `window`.
fn axis(bars: u64, span: f32, window: Option<Window>) -> Axis {
    axis_in(TimeSignature::default(), bars * BAR, span, window)
}

fn window(start: u64, visible: u64) -> Option<Window> {
    Some(Window {
        start: start as f64,
        visible: visible as f64,
    })
}

#[test]
fn a_one_bar_clip_shown_whole_numbers_its_beats_with_sixteenths_between() {
    // The 2026-11-18 tour: one bar at a 1/8 grid read "1" and nothing else.
    let mut one_bar = axis(1, 600.0, None);
    one_bar.grid = 480;
    assert_eq!(
        label_texts(&one_bar),
        ["1", "1.2", "1.3", "1.4", "2"],
        "beats 150 px apart are numbered; sixteenths 37.5 px apart are not"
    );
    assert_eq!(
        marks(&one_bar),
        Marks {
            label: BEAT,
            tick: Some(SIXTEENTH)
        }
    );
    // Wider, the same bar numbers its sixteenths (62.5 px) with thirty-seconds between.
    let wide = axis(1, 1000.0, None);
    assert!(
        label_texts(&wide).starts_with(&["1".into(), "1.1.2".into(), "1.1.3".into()]),
        "{:?}",
        label_texts(&wide)
    );
    assert_eq!(marks(&wide).tick, Some(SIXTEENTH / 2));
}

#[test]
fn whole_and_zoomed_take_one_rule() {
    // The second bar of four, zoomed to fill 600 px, reads as one bar shown whole does.
    assert_eq!(
        label_texts(&axis(4, 600.0, window(BAR, BAR))),
        ["2", "2.2", "2.3", "2.4", "3"]
    );
    assert_eq!(
        marks(&axis(4, 600.0, window(BAR, BAR))),
        marks(&axis(1, 600.0, None))
    );
}

#[test]
fn the_numbers_and_ticks_follow_the_zoom_not_the_grid() {
    let at = |grid| {
        let mut a = axis(2, 600.0, None);
        a.grid = grid;
        (label_texts(&a), marks(&a))
    };
    assert_eq!(at(120), at(1920), "a 1/32 and a 1/2 grid number alike");
    // Beats 75 px apart are numbered, with sixteenth ticks between even at a 1/2 grid.
    assert_eq!(
        at(1920).1,
        Marks {
            label: BEAT,
            tick: Some(SIXTEENTH)
        }
    );
}

#[test]
fn numbers_keep_forty_px_apart() {
    // Eight bars over 1400 px put beats 43.75 px apart: numbered, as Live numbered beats 46 pt
    // apart in its eight-bar sample (48 px, the least spacing before, numbered only bars).
    let eight = axis(8, 1400.0, None);
    assert_eq!(marks(&eight).label, BEAT);
    assert!(label_texts(&eight).contains(&"8.4".into()));
    // At 37.5 px they are not: bars, with beat ticks between.
    let tighter = axis(8, 1200.0, None);
    assert_eq!(
        marks(&tighter),
        Marks {
            label: BAR,
            tick: Some(BEAT)
        }
    );
}

#[test]
fn far_out_bars_step_by_powers_of_two() {
    // 48 bars over 900 px: two bars are 37.5 px, so the numbers step by four (1, 5, 9), never
    // by three (1, 4, 7) as a whole stride would.
    let texts = label_texts(&axis(48, 900.0, None));
    assert!(
        texts.starts_with(&["1".into(), "5".into(), "9".into()]),
        "{texts:?}"
    );
    assert_eq!(marks(&axis(48, 900.0, None)).tick, Some(BAR));
    // 512 bars over 600 px: bars are 1.2 px, so ticks step by eight bars (9.4 px) under
    // numbers every 64 bars.
    assert_eq!(
        marks(&axis(512, 600.0, None)),
        Marks {
            label: 64 * BAR,
            tick: Some(8 * BAR)
        }
    );
    assert_eq!(
        label_texts(&axis(512, 600.0, None))[..3],
        ["1", "65", "129"]
    );
}

#[test]
fn a_level_needs_room_for_its_widest_number() {
    // Sixteenths 42 px apart: room for "2.4.4" but not for "128.4.4".
    let face = crate::control::measure::Face::canvas(crate::style::detail::TEXT_SIZE as f32);
    let width = |text| crate::control::measure::width(text, face) + RULER_LABEL_PAD;
    assert!(width("2.4.4") <= 42.0 && width("128.4.4") > 42.0);
    let visible = SIXTEENTH * 600 / 42;
    assert_eq!(marks(&axis(2, 600.0, window(0, visible))).label, SIXTEENTH);
    assert_eq!(marks(&axis(128, 600.0, window(0, visible))).label, BEAT);
}

#[test]
fn short_ticks_go_one_level_under_the_numbers() {
    // 6/8: bars are numbered with eighth-note beats between.
    let six_eight = TimeSignature::new(6, 8).unwrap();
    let bar = six_eight.bar_length().ticks();
    let a = axis_in(six_eight, 16 * bar, 1000.0, None);
    assert_eq!(
        marks(&a),
        Marks {
            label: bar,
            tick: Some(480)
        }
    );
    // Ticks too close to see are left out: 128 bars over 400 px number every 16 bars, and
    // bars (3.1 px) give way to two bars (6.3 px).
    assert_eq!(
        marks(&axis(128, 400.0, None)),
        Marks {
            label: 16 * BAR,
            tick: Some(2 * BAR)
        }
    );
}

#[test]
fn bands_follow_the_zoom_and_shade_every_other_one() {
    // One bar over 600 px: beats are 150 px, so the second and fourth beats are shaded.
    let one = axis(1, 600.0, None);
    assert_eq!(
        band_spans(&one),
        [(LEFT + 150.0, LEFT + 300.0), (LEFT + 450.0, LEFT + 600.0)]
    );
    // Eight bars over 600 px: bars are 75 px, so the bands are two bars wide.
    assert_eq!(
        band_spans(&axis(8, 600.0, None)),
        [(LEFT + 150.0, LEFT + 300.0), (LEFT + 450.0, LEFT + 600.0)]
    );
}

#[test]
fn bands_keep_to_the_time_area_and_the_clip() {
    // A window from 1.2.3 for a bar and a half: bands every beat counted from the clip's start,
    // the second beat's band cut at the window's left edge and the eighth's at its right.
    let zoomed = axis(4, 600.0, window(BEAT + BEAT / 2, BAR + BAR / 2));
    assert_eq!(
        band_spans(&zoomed),
        [
            (LEFT, LEFT + 50.0),
            (LEFT + 150.0, LEFT + 250.0),
            (LEFT + 350.0, LEFT + 450.0),
            (LEFT + 550.0, LEFT + 600.0)
        ]
    );
    // A clip ending mid-band: the band stops at the clip's end.
    let short = axis_in(TimeSignature::default(), BAR + BEAT, 600.0, None);
    let spans = band_spans(&short);
    let end = short.x(BeatTime(BAR + BEAT));
    assert!(spans.iter().all(|(_, b)| *b <= end), "{spans:?}");
}
