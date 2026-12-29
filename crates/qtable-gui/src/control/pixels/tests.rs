use super::*;

/// Every scale the zooms make on a plain and a Retina screen, and two no zoom makes.
const SCALES: [f32; 9] = [0.75, 1.1, 1.25, 1.5, 1.75, 1.875, 2.5, 3.0, 2.25];

fn at(scale: f32) -> Pixels {
    Pixels::fitted(scale)
}

/// `points` in pixels, which have to be a whole number.
fn whole(points: f32, scale: f32) -> i32 {
    let pixels = points * scale;
    assert!(
        (pixels - pixels.round()).abs() < 0.01,
        "{points} pt is {pixels} pixels at {scale}"
    );
    pixels.round() as i32
}

fn rectangle(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
    Rectangle::new(Point::new(x, y), Size::new(width, height))
}

#[test]
fn a_line_of_a_point_takes_the_pixels_decided_for_each_zoom() {
    let line = |screen, zoom| {
        let pixels = Pixels::of(screen, zoom);
        whole(pixels.line(1.0), screen * zoom)
    };
    assert_eq!(
        [0.75, 1.0, 1.25, 1.5].map(|zoom| line(1.0, zoom)),
        [1, 1, 1, 2]
    );
    assert_eq!(
        [0.75, 1.0, 1.25, 1.5].map(|zoom| line(2.0, zoom)),
        [2, 2, 3, 3]
    );
}

#[test]
fn nothing_is_fitted_at_100_on_a_whole_screen() {
    assert_ne!(Pixels::of(1.5, 1.0).edge(3.3), 3.3);
    assert_ne!(Pixels::of(2.0, 1.5).edge(3.3), 3.3);
    let area = rectangle(3.3, 4.7, 10.1, 0.4);
    let whole = [1.0, 2.0, 3.0].map(|screen| Pixels::of(screen, 1.0));
    for none in whole.into_iter().chain([Pixels::UNFITTED]) {
        assert_eq!(none.line(0.4), 0.4);
        assert_eq!(none.edge(3.3), 3.3);
        assert_eq!(none.area(area), area);
        assert_eq!(none.mark(area), area);
        assert_eq!(none.cell(area, Size::new(1.0, 1.0)), area);
        assert_eq!(none.cells(area.size()), (area.size(), 1.0));
        assert_eq!(none.corner(area.position(), 1.0), area.position());
    }
}

#[test]
fn a_canvas_has_a_pixel_to_stand_on_at_every_scale() {
    for (screen, zoom, expected) in [
        (1.0, 1.0, 7.0),
        (2.0, 1.0, 7.5),
        (2.0, 1.5, 22.0 / 3.0),
        (1.5, 1.0, 22.0 / 3.0),
    ] {
        let place = Pixels::of(screen, zoom).place(7.3);
        assert!(
            (place - expected).abs() < 1e-4,
            "{place} at {screen}, {zoom}"
        );
    }
    assert_eq!(Pixels::UNFITTED.place(7.3), 7.3);
}

#[test]
fn a_thin_rectangle_is_as_thick_wherever_it_falls_and_never_gone() {
    for scale in SCALES {
        for thickness in [0.25, 1.0, 1.5, 2.0, 3.0, 4.0] {
            let expected = whole(at(scale).line(thickness), scale);
            assert!(expected >= 1);
            for step in 0..400 {
                let place = step as f32 * 0.13;
                let area = at(scale).area(rectangle(place, 0.0, thickness, 20.0));
                assert_eq!(whole(area.width, scale), expected, "{thickness} at {place}");
                let off = (whole(area.x, scale) as f32 - place * scale).abs();
                assert!(off <= 1.0, "{off} pixels off at {place}, {scale}");
            }
        }
    }
}

#[test]
fn a_line_along_a_fitted_box_s_edge_ends_with_the_box() {
    for scale in SCALES {
        for step in 0..200 {
            let far = at(scale).edge(10.0 + step as f32 * 0.7);
            let edge = whole(at(scale).edge(far), scale);
            for thickness in [1.0, 2.0] {
                let line = at(scale).area(rectangle(far - thickness, 0.0, thickness, 9.0));
                assert_eq!(whole(line.x + line.width, scale), edge, "{far} at {scale}");
            }
        }
    }
}

#[test]
fn cells_of_a_grid_keep_one_gap_between_them() {
    for scale in SCALES {
        let (gap, pitch) = (1.0, 21.0);
        let cell = |index: usize| {
            let area = rectangle(index as f32 * pitch, 0.0, pitch - gap, 5.0);
            at(scale).cell(area, Size::new(gap, 0.0))
        };
        let expected = whole(at(scale).line(gap), scale);
        let mut widths = vec![];
        for index in 0..100 {
            let (this, next) = (cell(index), cell(index + 1));
            let between = whole(next.x, scale) - whole(this.x + this.width, scale);
            assert_eq!(between, expected, "after cell {index} at {scale}");
            widths.push(whole(this.width, scale));
            // Fitting it again moves nothing.
            assert_eq!(
                whole(at(scale).area(this).width, scale),
                whole(this.width, scale)
            );
        }
        let (least, most) = (widths.iter().min().unwrap(), widths.iter().max().unwrap());
        assert!(
            most - least <= 1,
            "{least} to {most} pixels wide at {scale}"
        );
    }
}

#[test]
fn a_mark_is_one_size_wherever_it_falls() {
    for scale in SCALES {
        let expected = whole(at(scale).line(7.0), scale);
        for step in 0..200 {
            let place = step as f32 * 0.37;
            let mark = at(scale).mark(rectangle(place, place, 7.0, 7.0));
            assert_eq!(whole(mark.width, scale), expected);
            assert_eq!(whole(mark.height, scale), expected);
            whole(mark.x, scale);
        }
    }
}

#[test]
fn a_tick_stands_on_the_grid_line_under_it() {
    for scale in SCALES {
        for step in 0..300 {
            let x = step as f32 * 0.29;
            let drawn = at(scale).line(1.0);
            let line = at(scale).corner(Point::new(x, 0.0), 1.0).x - drawn / 2.0;
            assert_eq!(
                whole(at(scale).tick(x), scale),
                whole(line, scale),
                "{x} at {scale}"
            );
        }
    }
    assert_eq!(Pixels::UNFITTED.tick(3.4), 3.0);
}

#[test]
fn a_picture_of_cells_fits_its_box_in_whole_cells() {
    for scale in SCALES {
        let (cells, cell) = at(scale).cells(Size::new(96.0, 72.0));
        assert_eq!(whole(cell, scale), whole(at(scale).line(1.0), scale));
        assert_eq!((cells.width.fract(), cells.height.fract()), (0.0, 0.0));
        for (cells, room) in [(cells.width, 96.0), (cells.height, 72.0)] {
            let left = room - cells * cell;
            assert!((-0.01..cell).contains(&left), "{left} pt left at {scale}");
        }
    }
}
