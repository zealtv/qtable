//! One turn of a sine, 10 by 6 points: the mark of a control that a modulator moves, of a track that holds one, and of
//! the key on a modulator's title (designed 2027-01-01).
//!
//! It is drawn in whole pixels of the screen, column by column, so that it is as sharp at one pixel to the point as on
//! a Retina screen. A curve stroked by the renderer is grey at every step there.
use super::pixels::Pixels;
use iced::{Point, Rectangle, Size};

pub(crate) const SIZE: Size = Size::new(10.0, 6.0);
/// How thick its line is, in points, and a whole number of pixels.
const LINE: f32 = 1.3;

/// One with its top left at `at`, as rectangles to fill.
pub(crate) fn drawn(pixels: Pixels, at: Point) -> impl Iterator<Item = Rectangle> {
    let scale = pixels.scale();
    let at = Point::new(pixels.place(at.x), pixels.place(at.y));
    let (columns, rows) = columns(scale);
    let wide = columns.len() * 2;
    let hill = columns.into_iter().enumerate();
    // The second half is the first turned about the middle.
    let both = hill.flat_map(move |(x, [top, foot])| {
        [(x, [top, foot]), (wide - 1 - x, [rows - foot, rows - top])]
    });
    both.map(move |(x, [top, foot])| Rectangle {
        x: at.x + x as f32 / scale,
        y: at.y + top as f32 / scale,
        width: 1.0 / scale,
        height: (foot - top) as f32 / scale,
    })
}

/// Its first half at `scale` pixels to the point: from which row to which each column is inked. And how many rows
/// there are.
fn columns(scale: f32) -> (Vec<[usize; 2]>, usize) {
    let half = |length: f32| ((length * scale / 2.0).round() as usize).max(1);
    let (columns, rows) = (half(SIZE.width), 2 * half(SIZE.height));
    let line = ((LINE * scale).round() as usize).clamp(1, rows);
    let middle = (rows - line) as f32 / 2.0;
    let tops: Vec<usize> = (0..columns)
        .map(|x| {
            let along = (x as f32 + 0.5) / columns as f32;
            let up = (along * std::f32::consts::PI).sin();
            (middle * (1.0 - up)).round() as usize
        })
        .collect();
    let column = |x: usize| {
        let beside = [x.checked_sub(1), Some(x + 1)].into_iter().flatten();
        let higher = beside.filter_map(|x| tops.get(x)).min();
        // Up to where the column beside it ends, so that a steep part has no gap.
        let joins = higher.map_or(tops[x], |top| top + line);
        [tops[x].min(joins), tops[x] + line]
    };
    ((0..columns).map(column).collect(), rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pixels of one at `at`, as text.
    fn picture(scale: f32, at: Point) -> Vec<String> {
        let pixels = Pixels::of(scale, 1.0);
        let corner = Point::new(pixels.place(at.x), pixels.place(at.y));
        let mut cells = std::collections::BTreeSet::new();
        for area in drawn(pixels, at) {
            let whole = |length: f32| {
                let length = length * scale;
                assert!(
                    (length - length.round()).abs() < 1e-3,
                    "{length} at {scale}"
                );
                length.round() as usize
            };
            let (x, y) = (whole(area.x - corner.x), whole(area.y - corner.y));
            assert_eq!(whole(area.width), 1);
            cells.extend((y..y + whole(area.height)).map(|y| (y, x)));
        }
        let size = |at: fn(&(usize, usize)) -> usize| cells.iter().map(at).max().unwrap() + 1;
        let (rows, columns) = (size(|cell| cell.0), size(|cell| cell.1));
        let ink = |cell| if cells.contains(&cell) { '#' } else { '.' };
        let row = |y| (0..columns).map(|x| ink((y, x))).collect();
        (0..rows).map(row).collect()
    }

    #[test]
    fn it_is_a_line_of_whole_pixels_at_one_to_the_point() {
        let wanted = [
            ".###......",
            "#...#.....",
            "#...#.....",
            ".....#...#",
            ".....#...#",
            "......###.",
        ];
        assert_eq!(picture(1.0, Point::ORIGIN), wanted);
        assert_eq!(picture(1.0, Point::new(7.4, 2.3)), wanted, "wherever it is");
    }

    /// At every scale it is as large as it should be, has no gap, and is the same turned about its middle.
    #[test]
    fn it_has_no_gap_and_is_even_at_every_scale() {
        for scale in [0.75, 1.0, 1.25, 1.5, 2.0, 2.5, 3.0] {
            let rows = picture(scale, Point::new(3.3, 1.7));
            let (wide, tall) = (rows[0].len(), rows.len());
            assert!(
                (wide as f32 - SIZE.width * scale).abs() <= 1.0,
                "{scale}: {rows:#?}"
            );
            assert!(
                (tall as f32 - SIZE.height * scale).abs() <= 1.0,
                "{scale}: {rows:#?}"
            );
            let turned = rows
                .iter()
                .rev()
                .map(|row| row.chars().rev().collect::<String>());
            assert_eq!(rows, turned.collect::<Vec<_>>(), "{scale}");
            let inked = |x: usize| -> Vec<usize> {
                let column = (0..tall).filter(|y| rows[*y].as_bytes()[x] == b'#');
                column.collect()
            };
            for x in 1..wide {
                let (before, now) = (inked(x - 1), inked(x));
                let near = before
                    .iter()
                    .any(|a| now.iter().any(|b| a.abs_diff(*b) <= 1));
                assert!(near, "{scale}: a gap before column {x}: {rows:#?}");
            }
        }
    }
}
