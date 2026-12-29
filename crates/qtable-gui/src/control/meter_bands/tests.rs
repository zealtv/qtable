use super::*;
use crate::control::meter::{BOX_HEIGHT, BOX_WIDTH, fault_cell, interior, position};
use crate::control::pixels::Frame;

fn inks() -> Inks {
    Inks::of(&crate::control::LIVE_DARK)
}

fn the_box() -> Rectangle {
    Rectangle::with_size(Size::new(BOX_WIDTH, BOX_HEIGHT))
}

fn at(kind: BandKind, position: f32) -> BandMark {
    BandMark {
        kind,
        flow: position,
        column: position,
        foot: 0.0,
        sent: None,
    }
}

fn overlaps(a: Rectangle, b: Rectangle) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

fn inside(outer: Rectangle, rect: Rectangle) -> bool {
    rect.x >= outer.x
        && rect.y >= outer.y
        && rect.x + rect.width <= outer.x + outer.width
        && rect.y + rect.height <= outer.y + outer.height
}

/// Every rectangle one band draws.
fn all(rects: &BandRects) -> Vec<Rectangle> {
    let mut found = vec![rects.foot];
    found.extend(rects.column);
    found.extend(rects.bar);
    found.extend(rects.segments.iter().copied());
    found
}

#[test]
fn fifteen_bands_are_5_px_wide_and_sixteen_or_seventeen_4_px_in_the_96_by_72_box() {
    // The meter strip layout design call: 94 px inside the edge holds 15 bands at 5 px (6 px
    // pitch) and 16 at 4 px; "other" is the 17th.
    for (count, width) in [(15, 5.0), (16, 4.0), (17, 4.0)] {
        let layout = layout(the_box(), count);
        assert_eq!(layout.width, width, "{count} bands");
        assert_eq!(layout.pitch, width + 1.0);
    }
    assert_eq!(
        layout(the_box(), 1).width,
        11.0,
        "a lone band is the column's width"
    );
}

#[test]
fn from_one_to_seventeen_bands_each_fits_the_box_apart_and_centred() {
    let inner = interior(the_box());
    let mut widest = f32::MAX;
    for count in 1..=17 {
        let layout = layout(the_box(), count);
        assert!(layout.width >= 3.0, "{count}: {layout:?}");
        assert!(
            layout.width <= widest,
            "more bands are never wider: {count}"
        );
        widest = layout.width;
        let places: Vec<_> = (0..count)
            .map(|index| rects(the_box(), index, count, at(BandKind::Parameter, 1.0)))
            .collect();
        for (index, band) in places.iter().enumerate() {
            for rect in all(band) {
                assert!(inside(inner, rect), "{count} bands, band {index}: {rect:?}");
                assert_eq!(rect.width, layout.width);
            }
            if let Some(next) = places.get(index + 1) {
                assert_eq!(
                    next.foot.x - (band.foot.x + band.foot.width),
                    1.0,
                    "{count} bands: a 1 px gap between neighbours"
                );
            }
        }
        // Centred: the margins either side differ by at most the pixel that doesn't divide.
        let left = places[0].foot.x - inner.x;
        let last = places[count - 1].foot;
        let right = inner.x + inner.width - (last.x + last.width);
        assert!(
            (left - right).abs() <= 1.0,
            "{count}: {left} against {right}"
        );
    }
}

#[test]
fn a_box_too_narrow_for_its_bands_draws_nothing_outside_itself() {
    for size in [Size::new(0., 0.), Size::new(1., 1.), Size::new(20., 30.)] {
        let bounds = Rectangle::with_size(size);
        let renderer = crate::grid::test_renderer();
        let mut frame = Frame::new(&renderer, crate::control::pixels::Pixels::UNFITTED, size);
        let marks = vec![at(BandKind::Event, 1.0); 17];
        paint(&mut frame, bounds, &marks, &inks(), Color::WHITE, false);
        let _ = frame.into_geometry();
    }
}

#[test]
fn no_band_rises_into_the_fault_cell_s_corner_whatever_its_count_or_look() {
    let cell = fault_cell(the_box());
    let inner = interior(the_box());
    for count in 1..=17 {
        for kind in [BandKind::Event, BandKind::Parameter, BandKind::Other] {
            for index in 0..count {
                let band = rects(the_box(), index, count, at(kind, 1.0));
                for rect in all(&band) {
                    assert!(
                        !overlaps(rect, cell),
                        "{count} bands, {kind:?} {index}: {rect:?}"
                    );
                    assert!(rect.y >= cell.y + cell.height, "clear of the cell's rows");
                }
            }
        }
    }
    // And the box keeps the most it can: every band shares one ceiling, a pixel under the
    // cell, so a band's height reads the same whatever stands over it.
    let tallest = rects(the_box(), 0, 3, at(BandKind::Parameter, 1.0));
    assert_eq!(tallest.bar.map(|bar| bar.y), Some(ceiling(the_box())));
    assert_eq!(ceiling(the_box()), cell.y + cell.height + CELL_GAP);
    assert!(inner.height > 60.0, "62 px of travel over the foot");
}

#[test]
fn a_band_s_height_is_its_rate_on_peak_and_flow_s_log_scale() {
    let (floor, travel) = travel(the_box());
    for rate in [0.5, 1.0, 5.0, 30.0, 100.0, 500.0] {
        let band = rects(the_box(), 0, 4, at(BandKind::Parameter, position(rate)));
        let expected = (travel * position(rate)).round();
        let height = band.bar.map_or(0.0, |bar| bar.height);
        assert_eq!(height, expected, "{rate} a second");
        if let Some(bar) = band.bar {
            // It stands on the foot, a pixel above it.
            assert_eq!(bar.y + bar.height, floor - FOOT_HEIGHT - FOOT_GAP);
        }
    }
    // Below the floor of the scale there is nothing to draw but the foot.
    let quiet = rects(the_box(), 0, 4, at(BandKind::Parameter, position(0.4)));
    assert_eq!((quiet.column, quiet.bar), (None, None));
    // A decade is about 20 px over the 62 px of travel; a stream of 500 fills it.
    let full = rects(the_box(), 0, 4, at(BandKind::Parameter, position(500.0)));
    assert_eq!(full.bar.map(|bar| bar.height), Some(travel));
}

#[test]
fn events_are_segmented_and_parameters_solid() {
    let (_, travel) = travel(the_box());
    let hit = rects(the_box(), 2, 6, at(BandKind::Event, 0.5));
    assert_eq!(
        (hit.column, hit.bar),
        (None, None),
        "an event has no solid body"
    );
    assert!(hit.segments.len() >= 2);
    for pair in hit.segments.windows(2) {
        assert_eq!(pair[0].y - pair[1].y, SEGMENT_PITCH, "evenly stacked");
    }
    for segment in &hit.segments {
        assert_eq!(segment.height, SEGMENT_HEIGHT);
        assert_eq!(segment.width, layout(the_box(), 6).width);
    }
    // The stack stays within the height the rate asks for.
    let asked = (travel * 0.5).round();
    let top = hit.segments.last().unwrap();
    let base = hit.foot.y - FOOT_GAP;
    assert!(
        base - top.y <= asked + 1.0,
        "{} within {asked}",
        base - top.y
    );
    assert!(base - top.y >= asked - SEGMENT_PITCH, "and close to it");

    let level = rects(the_box(), 2, 6, at(BandKind::Parameter, 0.5));
    assert!(level.segments.is_empty(), "a parameter is solid");
    assert_eq!(level.bar.map(|b| b.height), Some(asked));
    assert_eq!(level.column.map(|b| b.height), Some(asked));
}

#[test]
fn a_hit_that_shows_always_draws_one_segment_and_a_hit_below_the_scale_none() {
    let (_, travel) = travel(the_box());
    let smallest = 1.0 / travel * 0.6;
    let tiny = rects(the_box(), 0, 3, at(BandKind::Event, smallest));
    assert_eq!(tiny.segments.len(), 1, "one pixel of rise still reads");
    let none = rects(the_box(), 0, 3, at(BandKind::Event, 0.0));
    assert!(none.segments.is_empty());
}

#[test]
fn a_stream_and_a_hit_at_the_same_height_reach_it_alike() {
    let stream = rects(the_box(), 1, 5, at(BandKind::Parameter, 0.7));
    let hit = rects(the_box(), 1, 5, at(BandKind::Event, 0.7));
    let stream_top = stream.bar.unwrap().y;
    let hit_top = hit.segments.last().unwrap().y;
    assert!(
        (hit_top - stream_top).abs() <= SEGMENT_PITCH,
        "{hit_top} and {stream_top}"
    );
}

#[test]
fn other_is_solid_like_a_parameter_and_its_own_kind() {
    let other = rects(the_box(), 16, 17, at(BandKind::Other, 0.6));
    assert!(other.segments.is_empty());
    assert!(other.bar.is_some() && other.column.is_some());
    assert_ne!(BandKind::Other, BandKind::Parameter);
}

#[test]
fn the_dim_column_stands_over_a_shorter_bar_for_a_parameter_that_hit_once() {
    let mark = BandMark {
        kind: BandKind::Parameter,
        flow: position(2.0),
        column: position(30.0),
        foot: 0.0,
        sent: None,
    };
    let band = rects(the_box(), 0, 3, mark);
    assert!(band.column.unwrap().height > band.bar.unwrap().height);
}

#[test]
fn the_foot_is_faint_at_rest_lit_after_a_send_and_in_between_on_the_way_down() {
    assert_eq!(foot_alpha(0.0, false), FOOT_FAINT);
    assert_eq!(foot_alpha(1.0, false), FOOT_LIT);
    assert!(foot_alpha(0.5, false) > FOOT_FAINT && foot_alpha(0.5, false) < FOOT_LIT);
    assert!(foot_alpha(0.25, false) < foot_alpha(0.75, false));
    for odd in [f32::NAN, f32::INFINITY, -3.0, 9.0] {
        let alpha = foot_alpha(odd, false);
        assert!((FOOT_FAINT..=FOOT_LIT).contains(&alpha), "{odd}: {alpha}");
    }
    // A band that has never been lit still has its foot: a quiet address stays visible.
    let band = rects(the_box(), 0, 1, at(BandKind::Event, 0.0));
    assert_eq!(band.foot.height, FOOT_HEIGHT);
}

#[test]
fn odd_readings_and_every_look_paint() {
    let renderer = crate::grid::test_renderer();
    for size in [Size::new(BOX_WIDTH, BOX_HEIGHT), Size::new(27., 96.)] {
        let mut frame = Frame::new(&renderer, crate::control::pixels::Pixels::UNFITTED, size);
        let marks: Vec<_> = [
            (BandKind::Event, 0.4),
            (BandKind::Parameter, 1.0),
            (BandKind::Other, f32::NAN),
            (BandKind::Parameter, f32::INFINITY),
            (BandKind::Event, -1.0),
        ]
        .into_iter()
        .map(|(kind, position)| at(kind, position))
        .collect();
        paint(
            &mut frame,
            Rectangle::with_size(size),
            &marks,
            &inks(),
            Color::WHITE,
            false,
        );
        paint(
            &mut frame,
            Rectangle::with_size(size),
            &[],
            &inks(),
            Color::WHITE,
            true,
        );
        let _ = frame.into_geometry();
    }
}

#[test]
fn a_press_finds_the_band_whose_column_it_lands_in_from_the_floor_to_the_top() {
    for count in [1, 5, 15, 16, 17] {
        let layout = layout(the_box(), count);
        let inside = interior(the_box());
        for band in 0..count {
            let left = layout.left + band as f32 * layout.pitch;
            // Anywhere in the band's width, and in the gap after it: the pixel a narrow band
            // would be missed by.
            for dx in [0.0, layout.width - 0.5, layout.pitch - 0.5] {
                for y in [
                    inside.y,
                    inside.y + inside.height / 2.0,
                    inside.y + inside.height - 0.5,
                ] {
                    assert_eq!(
                        band_at(the_box(), count, Point::new(left + dx, y)),
                        Some(band),
                        "{count} bands, band {band}, dx {dx}, y {y}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_press_beside_the_bands_or_outside_the_drawing_area_finds_none() {
    let layout = layout(the_box(), 4);
    let mid = interior(the_box()).center_y();
    assert_eq!(
        band_at(the_box(), 4, Point::new(layout.left - 0.5, mid)),
        None
    );
    assert_eq!(
        band_at(
            the_box(),
            4,
            Point::new(layout.left + 4.0 * layout.pitch + 0.5, mid)
        ),
        None
    );
    // On the well's 1 px edge, and outside the box.
    assert_eq!(band_at(the_box(), 4, Point::new(layout.left, 0.5)), None);
    assert_eq!(band_at(the_box(), 4, Point::new(layout.left, -3.0)), None);
    // No bands, no band.
    assert_eq!(band_at(the_box(), 0, Point::new(40.0, mid)), None);
}

#[test]
fn a_colour_s_foot_has_a_rule_over_it_and_every_height_but_the_top_is_its_neighbour_s() {
    let bounds = the_box();
    let height = |rects: &BandRects| rects.column.map_or(0.0, |column| column.height);
    for step in 0..=100 {
        let plain = at(BandKind::Parameter, step as f32 / 100.0);
        let coloured = BandMark {
            sent: Some([1.0, 0.0, 0.0]),
            ..plain
        };
        let (plain, coloured) = (rects(bounds, 0, 2, plain), rects(bounds, 1, 2, coloured));
        assert_eq!(plain.rule, None);
        let rule = coloured.rule.expect("a rule");
        assert_eq!(coloured.foot.y, plain.foot.y);
        assert_eq!((rule.y + rule.height, rule.height), (coloured.foot.y, 1.0));
        let tops = [&plain, &coloured].map(|rects| rects.column.map_or(bounds.height, |c| c.y));
        assert!(tops[1] >= ceiling(bounds), "clear of the fault cell");
        if let Some(column) = coloured.column {
            assert_eq!(
                rule.y - column.y - column.height,
                1.0,
                "a gap over the rule"
            );
        }
        let most = plain.foot.y - 1.0 - ceiling(bounds) - 1.0;
        assert_eq!(height(&coloured), height(&plain).min(most));
    }
}

#[test]
fn a_colour_s_foot_fades_less_far_and_is_veiled_where_the_strip_sends_nowhere() {
    assert_eq!((foot_alpha(1.0, true), foot_alpha(0.0, true)), (1.0, 0.45));
    assert!(foot_alpha(0.0, true) > foot_alpha(0.0, false));
    let red = [1.0, 0.0, 0.0];
    let (sent, veiled) = (inks().sent(red, false), inks().sent(red, true));
    assert_eq!([sent.r, sent.g, sent.b], red);
    assert!(veiled.r < 0.5 && veiled.r > veiled.g, "{veiled:?}");
}
