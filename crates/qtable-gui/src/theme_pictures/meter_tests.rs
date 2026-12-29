//! At 100 % the meters stand on whole pixels at every height of the window, though the grid over them takes
//! three parts of five of what the panes share.
use super::{Picture, scenes};
use crate::control::meter::{BOX_HEIGHT, BOX_WIDTH};
use crate::control_focus::{ControlOwner, View};
use crate::device_chain::typing_tests::Window;
use crate::drafts::ControlId;
use crate::style::detail::CONTROL_GAP;
use iced::{Point, Rectangle, Size};
use qtable_engine::model::TrackId;

/// The strip's meter: over its Activator, which says where it is.
fn meter(window: &Window, strip: TrackId) -> Rectangle {
    let owner = ControlOwner::Track(strip);
    let under = window.bounds(ControlId::action(View::Mixer, "activator", owner));
    let corner = Point::new(under.x, under.y - CONTROL_GAP - BOX_HEIGHT);
    Rectangle::new(corner, Size::new(BOX_WIDTH, BOX_HEIGHT))
}

/// The pixels of `area`, by row, from the pixel nearest its corner.
fn cut(picture: &Picture, area: Rectangle, scale: f32) -> Vec<Vec<[u8; 4]>> {
    let area = area * scale;
    let (left, top) = (area.x.round() as usize, area.y.round() as usize);
    let (width, height) = (area.width.round() as usize, area.height.round() as usize);
    let pixels = picture.pixels.as_chunks::<4>().0;
    (top..top + height)
        .map(|row| row * picture.width as usize + left)
        .map(|from| pixels[from..from + width].to_vec())
        .collect()
}

/// The meters of the first strips are the same to the pixel whether the window's height puts the Mixer row on a
/// whole point or on either side of the middle between two.
fn as_sharp_at_every_height(screen: f32) {
    let mut window = scenes::mixer_score("set");
    crate::zoom::on_screen(&mut window.app, screen);
    let strip = window.app.project().tracks[0].id;
    let mut sharp = None;
    for (height, whole) in [(903.0, true), (900.0, false), (901.0, false)] {
        // Room for seven strips, and no more: most of the time goes on the pixels.
        let size = Size::new(1100.0, height);
        window.resize(size);
        window.app.dividers.resize_window(size);
        let first = meter(&window, strip);
        let off = (first.y * screen - (first.y * screen).round()).abs();
        assert_eq!(
            off < 0.01,
            whole,
            "{height} high puts the row at {}",
            first.y
        );
        let all = Rectangle::new(first.position(), Size::new(700.0, first.height));
        let meters = cut(&Picture::at(&mut window, screen), all, screen);
        let sharp = sharp.get_or_insert_with(|| meters.clone());
        assert!(
            meters == *sharp,
            "{height} high, {screen} pixels to the point"
        );
    }
}

#[test]
fn the_meters_are_as_sharp_at_every_height_on_a_plain_screen() {
    as_sharp_at_every_height(1.0);
}

#[test]
fn the_meters_are_as_sharp_at_every_height_on_a_retina_screen() {
    as_sharp_at_every_height(2.0);
}

/// On a graphics card: the software renderer puts a rectangle on whole pixels by itself.
#[test]
fn the_level_column_has_no_soft_side() {
    for screen in [1.0, 2.0] {
        let Some(card) = crate::control::pixels::screen_tests::card() else {
            return;
        };
        let mut window = scenes::mixer_busy().sized(Size::new(1100.0, 900.0));
        window.renderer = card;
        crate::zoom::on_screen(&mut window.app, screen);
        let strip = window.app.project().outputs[1].id;
        let area = meter(&window, strip);
        let meter = cut(&Picture::at(&mut window, screen), area, screen);
        // Low in the bar, across it: the well, the bar and the well again, inside the well's edge.
        let row = &meter[meter.len() - (6.0 * screen) as usize];
        let inside = &row[screen as usize..row.len() - screen as usize];
        let runs: Vec<_> = inside.chunk_by(|a, b| a == b).map(<[_]>::len).collect();
        assert_eq!(runs.len(), 3, "{runs:?} at {screen}");
        assert_eq!(runs[1], (11.0 * screen) as usize, "{runs:?} at {screen}");
    }
}
