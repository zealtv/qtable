//! A group's slot at every width: the triangle keeps its square, and the clips' colour what is beside it.
use super::*;
use crate::control::pixels::{Frame, Pixels};
use crate::control::{LIVE_DARK, LIVE_LIGHT, Theme};
use iced::advanced::graphics::geometry::Renderer as _;
use iced::advanced::{Renderer as _, renderer::Headless};
use iced::{Color, Size};
use qtable_engine::model::{BeatTime, ClipId, LIVE_CLIP_PALETTE, Project};

/// The least width of a column, to where the stripes have long had all their room.
const WIDTHS: std::ops::RangeInclusive<u16> = 24..=64;

/// A group of one track, whose clip is in colour `colour` of the palette, or that has none.
fn project(colour: Option<usize>) -> Project {
    let mut project = crate::files::new_project();
    let member = project.tracks[0].id;
    let clip =
        |i| Clip::new(ClipId(1), "clip", BeatTime(960), LIVE_CLIP_PALETTE[i]).expect("a clip");
    project.tracks[0].slots[0].clip = colour.map(clip);
    let rows = project.scenes.len();
    project.insert_group(Track::new_group(TrackId(107), "G", rows), &[member]);
    project
}

/// The group's first slot, `width` wide, as rows of pixels, `scale` of them to the point.
fn slot(
    project: &Project,
    theme: Theme,
    width: u16,
    folded: bool,
    scale: f32,
) -> Vec<Vec<[u8; 4]>> {
    let mut grid = test_support::grid(project);
    grid.theme = theme;
    let mut column = grid.layout.columns[0].clone();
    column.width = f32::from(width);
    let mut renderer = test_renderer();
    let size = Size::new(column.width, grid.layout.header_h + CELL_H);
    renderer.reset(Rectangle::with_size(size * scale));
    let mut frame = Frame::new(&renderer, Pixels::of(1.0, scale), size);
    group_column::slots(&mut frame, &grid, &column, 0.0, folded);
    renderer.draw_geometry(frame.into_geometry());
    let whole = Size::new((size.width * scale) as u32, (size.height * scale) as u32);
    // The frame has put it on pixels already.
    let pixels = renderer.screenshot(whole, 1.0, Color::BLACK);
    let rows: Vec<_> = pixels
        .as_chunks::<4>()
        .0
        .chunks(whole.width as usize)
        .map(<[[u8; 4]]>::to_vec)
        .collect();
    rows[(grid.layout.header_h * scale) as usize..].to_vec()
}

/// Every width, folded or not, in each theme.
fn every_slot() -> impl Iterator<Item = ((&'static str, Theme), u16, bool)> {
    let themes = [("Dark", LIVE_DARK), ("Light", LIVE_LIGHT)].into_iter();
    themes.flat_map(|theme| {
        WIDTHS.flat_map(move |width| [false, true].map(|folded| (theme, width, folded)))
    })
}

#[test]
fn the_triangle_keeps_its_square_and_the_colour_shows_beside_it_at_every_width() {
    let palette = [0, 13];
    let coloured = palette.map(|colour| project(Some(colour)));
    let square = CELL_H as usize;
    for ((name, theme), width, folded) in every_slot() {
        let about = format!("{name} at {width} pt, folded: {folded}");
        let drawn = coloured
            .each_ref()
            .map(|project| slot(project, theme, width, folded, 1.0));
        // The square holds the triangle and nothing of the clip's: it is the same beside any colour, and as
        // it is in a wide column.
        let wide = slot(&coloured[0], theme, 104, folded, 1.0);
        for (row, wide) in wide.iter().enumerate() {
            // The stripes' rounded ends have always come a point into it where they first have all their room.
            let clear = if width == 36 && !folded {
                square - 1
            } else {
                square
            };
            for drawn in &drawn {
                assert_eq!(drawn[row][..clear], wide[..clear], "{about}, row {row}");
            }
        }
        for (drawn, colour) in drawn.iter().zip(palette) {
            let colour = draw::colour(LIVE_CLIP_PALETTE[colour]).into_rgba8();
            let shown = drawn.iter().flatten().filter(|pixel| **pixel == colour);
            // The bar at the least width is two points by sixteen.
            assert!(shown.count() >= 32, "the clip's colour, {about}");
        }
    }
}

#[test]
fn the_stripes_change_only_where_they_met_the_triangle_or_were_too_narrow_to_read() {
    for width in WIDTHS.map(f32::from) {
        let open = group_column::striped(width, false);
        let folded = group_column::striped(width, true);
        if width >= 36.0 {
            assert_eq!(open, Some((width - 16.0, 14.0)), "{width}");
        }
        assert_eq!(folded.is_some(), width >= 31.0, "{width}");
        if let Some(folded) = folded {
            assert_eq!(folded, (22.0, width - 24.0));
        }
    }
    assert_eq!(group_column::striped(30.0, false), Some((21.0, 7.0)));
    assert_eq!(group_column::striped(24.0, false), None, "a bar");
}

#[test]
fn the_least_width_keeps_them_apart_at_every_zoom() {
    let coloured = [0, 13].map(|colour| project(Some(colour)));
    for scale in [0.75, 1.25, 1.5, 2.0, 2.5, 3.0] {
        for theme in [LIVE_DARK, LIVE_LIGHT] {
            let [one, other] = coloured
                .each_ref()
                .map(|project| slot(project, theme, 24, false, scale));
            let square = (CELL_H * scale) as usize;
            let middle = one.len() / 2;
            assert_eq!(one[middle][..square], other[middle][..square], "at {scale}");
            let colour = draw::colour(LIVE_CLIP_PALETTE[0]).into_rgba8();
            let shown = one[middle].iter().filter(|pixel| **pixel == colour);
            assert!(shown.count() >= scale.max(1.0) as usize, "at {scale}");
        }
    }
}
