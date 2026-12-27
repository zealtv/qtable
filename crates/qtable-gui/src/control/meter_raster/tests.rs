use super::*;
use crate::control::meter::{BOX_HEIGHT, BOX_WIDTH, fault_cell};

fn the_box() -> Rectangle {
    Rectangle::with_size(Size::new(BOX_WIDTH, BOX_HEIGHT))
}

fn tick(age: f32, row: usize) -> RasterMark {
    RasterMark {
        age,
        row,
        look: MarkLook::Tick,
    }
}

fn trace(age: f32, row: usize, value: f32) -> RasterMark {
    RasterMark {
        age,
        row,
        look: MarkLook::Trace(value),
    }
}

fn raster(rows: usize, marks: Vec<RasterMark>) -> Raster {
    Raster::new(rows, false, marks)
}

fn inside(outer: Rectangle, rect: Rectangle) -> bool {
    rect.x >= outer.x
        && rect.y >= outer.y
        && rect.x + rect.width <= outer.x + outer.width
        && rect.y + rect.height <= outer.y + outer.height
}

fn only(pieces: Vec<Piece>, role: Role) -> Vec<Piece> {
    pieces.into_iter().filter(|p| p.role == role).collect()
}

#[test]
fn time_maps_evenly_to_x_with_the_newest_flush_right_and_two_seconds_flush_left() {
    let plot = plot(the_box());
    assert_eq!(plot.width, 94.0, "2 s across the 94 px inside the edge");
    let right = plot.x + plot.width;
    assert_eq!(x_of(plot, 0.0) + MARK_WIDTH, right, "now ends at the edge");
    assert_eq!(x_of(plot, WINDOW), plot.x, "two seconds back starts at it");
    // Evenly: 46 px of the 92 px span at one second, and never forward in time.
    assert_eq!(x_of(plot, 1.0), plot.x + 46.0);
    let xs: Vec<f32> = (0..=20).map(|n| x_of(plot, n as f32 * 0.1)).collect();
    assert!(xs.windows(2).all(|pair| pair[0] > pair[1]), "{xs:?}");
    // An older mark stands left of the plot, to slide off; a future or odd age stands at now.
    assert!(x_of(plot, WINDOW + 0.2) < plot.x);
    assert_eq!(x_of(plot, -1.0), x_of(plot, 0.0));
    assert_eq!(x_of(plot, f32::NAN), x_of(plot, 0.0));
}

#[test]
fn the_plot_starts_under_the_fault_cell_so_the_cell_keeps_its_corner() {
    let cell = fault_cell(the_box());
    let plot = plot(the_box());
    assert!(plot.y > cell.y + cell.height, "a gap under the cell");
    assert_eq!(
        plot.y + plot.height,
        interior(the_box()).y + interior(the_box()).height
    );
    // Whatever stands in the top row of the busiest strip stays clear of the cell.
    let busy = raster(17, (0..40).map(|n| tick(n as f32 * 0.05, 0)).collect());
    for piece in pieces(the_box(), &busy) {
        assert!(piece.rect.y >= plot.y, "{piece:?}");
        assert!(piece.rect.y > cell.y + cell.height);
    }
}

#[test]
fn from_one_to_seventeen_rows_share_the_height_in_whole_pixels_and_none_is_under_three() {
    let plot = plot(the_box());
    for rows in 1..=17 {
        let mut edge = plot.y;
        for row in 0..rows {
            let (top, height) = row_span(plot, rows, row);
            assert_eq!(
                top, edge,
                "{rows} rows: row {row} starts where the last ended"
            );
            assert_eq!(top.fract(), 0.0);
            assert_eq!(height.fract(), 0.0);
            assert!(height >= 3.0, "{rows} rows: row {row} is {height} px");
            edge = top + height;
        }
        assert_eq!(edge, plot.y + plot.height, "{rows} rows fill the plot");
    }
    // Rows are as even as whole pixels allow.
    let heights: Vec<f32> = (0..17).map(|row| row_span(plot, 17, row).1).collect();
    let (lo, hi) = (
        heights.iter().cloned().fold(f32::MAX, f32::min),
        heights.iter().cloned().fold(0.0, f32::max),
    );
    assert!(hi - lo <= 1.0, "{heights:?}");
}

#[test]
fn a_row_asked_for_past_the_last_is_the_last() {
    let plot = plot(the_box());
    assert_eq!(row_span(plot, 3, 9), row_span(plot, 3, 2));
    assert_eq!(row_span(plot, 0, 0), row_span(plot, 1, 0));
}

#[test]
fn an_event_draws_a_tick_across_its_row_and_a_parameter_draws_a_dot_at_its_value() {
    let plot = plot(the_box());
    let both = raster(2, vec![tick(0.5, 0), trace(0.5, 1, 1.0)]);
    let drawn = pieces(the_box(), &both);
    let (top0, height0) = row_span(plot, 2, 0);
    let (top1, _) = row_span(plot, 2, 1);
    let ticks = only(drawn.clone(), Role::Tick);
    assert_eq!(ticks.len(), 1);
    assert_eq!(ticks[0].row, 0);
    assert_eq!(ticks[0].rect.y, top0);
    assert_eq!(ticks[0].rect.height, height0 - 1.0, "the row less its gap");
    assert_eq!(ticks[0].rect.width, 2.0);
    let dots = only(drawn, Role::Dot);
    assert_eq!(dots.len(), 1);
    assert_eq!(dots[0].row, 1);
    assert_eq!(
        dots[0].rect.y, top1,
        "a full-scale value stands at the top of its row"
    );
    assert_eq!(
        dots[0].rect.x, ticks[0].rect.x,
        "both sent at the same time"
    );
}

#[test]
fn a_dot_stands_higher_for_a_higher_value_and_stays_inside_its_row() {
    let plot = plot(the_box());
    for rows in [1, 4, 17] {
        let (top, height) = row_span(plot, rows, 0);
        let ys: Vec<f32> = [0.0, 0.25, 0.5, 0.75, 1.0]
            .iter()
            .map(|v| {
                let drawn = pieces(the_box(), &raster(rows, vec![trace(0.3, 0, *v)]));
                let dot = only(drawn, Role::Dot)[0].rect;
                assert!(dot.y >= top && dot.y + dot.height <= top + height - 1.0 + 0.001);
                dot.y
            })
            .collect();
        assert!(
            ys.windows(2).all(|pair| pair[0] >= pair[1]),
            "{rows} rows: {ys:?}"
        );
        assert!(ys[0] > ys[4], "{rows} rows: the scale has travel: {ys:?}");
    }
}

#[test]
fn a_value_outside_zero_to_one_or_not_a_number_stays_on_the_scale() {
    let plot = plot(the_box());
    let (top, height) = row_span(plot, 1, 0);
    for value in [-5.0, 7.0, f32::NAN, f32::INFINITY] {
        let drawn = pieces(the_box(), &raster(1, vec![trace(0.3, 0, value)]));
        let dot = only(drawn, Role::Dot)[0].rect;
        assert!(dot.y >= top && dot.y + dot.height <= top + height);
    }
}

#[test]
fn a_ramp_reads_as_a_ramp_and_a_steady_value_as_a_flat_line() {
    let ramp: Vec<RasterMark> = (0..10)
        .map(|n| trace(1.8 - n as f32 * 0.2, 0, n as f32 / 9.0))
        .collect();
    let dots = only(pieces(the_box(), &raster(1, ramp)), Role::Dot);
    assert_eq!(dots.len(), 10);
    // Oldest first in the marks, so newest last in the pieces' reverse: heights fall to the left.
    let mut by_x = dots.clone();
    by_x.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x));
    assert!(
        by_x.windows(2).all(|pair| pair[0].rect.y >= pair[1].rect.y),
        "a rising value climbs to the right"
    );
    assert!(by_x[0].rect.y > by_x[9].rect.y);
    let steady: Vec<RasterMark> = (0..10)
        .map(|n| trace(1.8 - n as f32 * 0.2, 0, 0.5))
        .collect();
    let dots = only(pieces(the_box(), &raster(1, steady)), Role::Dot);
    assert!(dots.iter().all(|d| d.rect.y == dots[0].rect.y), "flat");
}

#[test]
fn a_dot_holds_its_value_in_a_dim_line_out_to_the_next_dot_only_where_there_is_a_gap() {
    let apart = raster(1, vec![trace(1.5, 0, 0.2), trace(0.5, 0, 0.8)]);
    let drawn = pieces(the_box(), &apart);
    let holds = only(drawn.clone(), Role::Hold);
    assert_eq!(holds.len(), 1, "one line, between the two");
    let (older, newer) = (only(drawn.clone(), Role::Dot), holds[0].rect);
    let older = older
        .iter()
        .map(|d| d.rect)
        .min_by(|a, b| a.x.total_cmp(&b.x))
        .unwrap();
    let newest = only(drawn, Role::Dot)
        .iter()
        .map(|d| d.rect)
        .max_by(|a, b| a.x.total_cmp(&b.x))
        .unwrap();
    assert_eq!(
        newer.x,
        older.x + older.width,
        "it starts where the older dot ends"
    );
    assert_eq!(
        newer.x + newer.width,
        newest.x,
        "and ends where the newer begins"
    );
    assert_eq!(newer.y, older.y, "at the older dot's value");
    assert_eq!(newer.height, 1.0);
    // The newest dot holds nothing to its right, and touching dots hold nothing between them.
    let touching = raster(1, vec![trace(0.02, 0, 0.2), trace(0.0, 0, 0.8)]);
    assert!(only(pieces(the_box(), &touching), Role::Hold).is_empty());
    let single = raster(1, vec![trace(0.5, 0, 0.5)]);
    assert!(only(pieces(the_box(), &single), Role::Hold).is_empty());
}

#[test]
fn a_hold_runs_between_a_row_s_own_dots_not_across_rows() {
    let two_rows = raster(
        2,
        vec![trace(1.5, 0, 0.5), trace(1.0, 1, 0.5), trace(0.5, 0, 0.5)],
    );
    let holds = only(pieces(the_box(), &two_rows), Role::Hold);
    assert_eq!(holds.len(), 1);
    assert_eq!(holds[0].row, 0, "row 1 has one dot and holds nothing");
}

#[test]
fn marks_are_clipped_to_the_plot_and_the_oldest_slide_off_the_left() {
    let plot = plot(the_box());
    let slid = raster(
        1,
        vec![
            tick(WINDOW + 1.0 / 47.0, 0),
            tick(WINDOW + 1.0, 0),
            tick(0.0, 0),
        ],
    );
    let drawn = pieces(the_box(), &slid);
    assert!(drawn.iter().all(|p| inside(plot, p.rect)), "{drawn:?}");
    assert_eq!(drawn.len(), 2, "the one far off the left is gone");
    let half: Vec<f32> = drawn.iter().map(|p| p.rect.width).collect();
    assert!(
        half.contains(&1.0),
        "a mark half off the plot keeps its inside half: {half:?}"
    );
}

#[test]
fn marks_for_a_row_that_is_not_there_draw_nothing_and_an_empty_raster_draws_nothing() {
    assert!(pieces(the_box(), &raster(2, vec![tick(0.1, 2), tick(0.1, 99)])).is_empty());
    assert!(pieces(the_box(), &raster(0, vec![tick(0.1, 0)])).is_empty());
    assert!(pieces(the_box(), &raster(3, Vec::new())).is_empty());
}

#[test]
fn everything_stays_inside_the_plot_for_every_row_count() {
    let plot = plot(the_box());
    for rows in 1..=17 {
        let marks: Vec<RasterMark> = (0..rows)
            .flat_map(|row| {
                [
                    tick(0.0, row),
                    tick(2.0, row),
                    trace(1.0, row, 0.0),
                    trace(0.5, row, 1.0),
                ]
            })
            .collect();
        for piece in pieces(the_box(), &raster(rows, marks)) {
            assert!(inside(plot, piece.rect), "{rows} rows: {piece:?}");
        }
    }
}

#[test]
fn other_is_the_last_row_only_when_the_raster_says_so() {
    let with = Raster::new(3, true, Vec::new());
    assert!(with.is_other(2));
    assert!(!with.is_other(1));
    let without = Raster::new(3, false, Vec::new());
    assert!(!without.is_other(2));
    assert!(!Raster::new(0, true, Vec::new()).is_other(0));
}

#[test]
fn painting_draws_every_state_and_odd_boxes_without_trouble() {
    let renderer = crate::grid::test_renderer();
    let marks = vec![
        tick(0.4, 0),
        trace(0.2, 1, 0.5),
        trace(0.1, 1, 0.9),
        tick(0.0, 2),
    ];
    for size in [
        Size::new(BOX_WIDTH, BOX_HEIGHT),
        Size::new(6., 40.),
        Size::new(0., 0.),
    ] {
        let mut frame = Frame::new(&renderer, crate::control::pixels::Pixels::UNFITTED, size);
        paint(
            &mut frame,
            Rectangle::with_size(size),
            &Raster::new(3, true, marks.clone()),
            Color::WHITE,
        );
        let _ = frame.into_geometry();
    }
}

#[test]
fn marks_that_land_on_the_same_pixels_draw_once_so_a_dense_strip_costs_no_more_than_it_shows() {
    // Two hundred ticks and two hundred dots on one row, a few ms apart: far more than pixels.
    let dense: Vec<RasterMark> = (0..200)
        .flat_map(|n| {
            let age = n as f32 * 0.01;
            [tick(age, 0), trace(age, 1, 0.5)]
        })
        .collect();
    let drawn = pieces(the_box(), &raster(2, dense));
    let ticks = only(drawn.clone(), Role::Tick).len();
    let dots = only(drawn, Role::Dot).len();
    assert!(
        ticks <= 94 && dots <= 94,
        "{ticks} ticks, {dots} dots: at most a column each"
    );
    assert!(
        ticks > 40 && dots > 40,
        "and still the whole window: {ticks}, {dots}"
    );
    // Distinct places draw: the same instant on two rows is two marks, and the same row at two
    // heights is two dots.
    let two = raster(2, vec![tick(0.5, 0), tick(0.5, 1)]);
    assert_eq!(pieces(the_box(), &two).len(), 2);
    let tall = raster(1, vec![trace(0.5, 0, 0.0), trace(0.5, 0, 1.0)]);
    assert_eq!(only(pieces(the_box(), &tall), Role::Dot).len(), 2);
}
