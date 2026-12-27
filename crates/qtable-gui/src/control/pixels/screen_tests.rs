//! Lines measured in the pixels a graphics card draws, off screen. The software renderer puts nothing on
//! whole pixels, so on a machine with no card these say so and pass.
use super::*;
use iced::advanced::renderer::Headless;

/// What the zooms make of a plain and a Retina screen, but for the whole ones at 100 %.
pub(super) const SCALES: [f32; 5] = [0.75, 1.25, 1.5, 2.5, 3.0];
const GROUND: Color = Color::BLACK;
const INK: Color = Color::WHITE;
pub(super) const SCROLLED: &str = "scrolled";

pub(super) fn card() -> Option<Renderer> {
    let made = <Renderer as Headless>::new(iced::Font::DEFAULT, 12.into(), Some("wgpu"));
    let card = iced::futures::executor::block_on(made);
    if card.is_none() {
        eprintln!("skipped: no graphics card to draw with");
    }
    card
}

/// How bright each pixel is, by row, of `element` drawn at `scale`, what is `SCROLLED` in it moved by
/// `scrolled` points.
pub(super) fn shot(
    renderer: &mut Renderer,
    element: impl Into<Element<'static, ()>>,
    scale: f32,
    size: Size,
    scrolled: Vector,
) -> Vec<Vec<u8>> {
    let mut element = element.into();
    let mut tree = Tree::new(&element);
    let limits = layout::Limits::new(Size::ZERO, Size::new(900.0, 900.0));
    let node = element.as_widget_mut().layout(&mut tree, renderer, &limits);
    let all = Rectangle::with_size(size);
    let to = iced::advanced::widget::operation::scrollable::AbsoluteOffset {
        x: Some(scrolled.x),
        y: Some(scrolled.y),
    };
    let mut scroll =
        iced::advanced::widget::operation::scrollable::scroll_to::<()>(SCROLLED.into(), to);
    (element.as_widget_mut()).operate(&mut tree, Layout::new(&node), renderer, &mut scroll);
    renderer.reset(all);
    let style = renderer::Style { text_color: INK };
    renderer.with_layer(all, |renderer| {
        element.as_widget().draw(
            &tree,
            renderer,
            &iced::Theme::Dark,
            &style,
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &all,
        );
    });
    let (width, height) = ((size.width * scale) as u32, (size.height * scale) as u32);
    let pixels = Headless::screenshot(renderer, Size::new(width, height), scale, GROUND);
    let bright: Vec<u8> = pixels.chunks(4).map(|pixel| pixel[1]).collect();
    bright.chunks(width as usize).map(<[u8]>::to_vec).collect()
}

/// The lines crossed by `pixels`, as (first pixel, thickness). None may be soft.
pub(super) fn lines(pixels: &[u8], about: &str) -> Vec<(usize, usize)> {
    let mut lines: Vec<(usize, usize)> = vec![];
    for (at, &bright) in pixels.iter().enumerate() {
        assert!(
            bright == 0 || bright == 255,
            "{bright} at pixel {at}: {about}"
        );
        if bright == 0 {
            continue;
        }
        match lines.last_mut() {
            Some((from, thickness)) if *from + *thickness == at => *thickness += 1,
            _ => lines.push((at, 1)),
        }
    }
    lines
}

/// Rules down and across, every `PITCH` points, in a canvas of a side of `SIDE`.
#[derive(Clone, Copy)]
struct Rules(Pixels);
const PITCH: f32 = 7.3;
const SIDE: f32 = 80.0;
const RULES: usize = 10;

impl canvas::Program<()> for Rules {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, self.0, bounds.size());
        for rule in 1..=RULES {
            let at = rule as f32 * PITCH;
            // Down in the upper half, across in the lower.
            frame.rule(Point::new(at, 0.0), Point::new(at, 30.0), INK, 1.0);
            let y = 40.0 + rule as f32 * 3.3;
            frame.rule(Point::new(0.0, y), Point::new(SIDE, y), INK, 1.0);
        }
        vec![frame.into_geometry()]
    }
}

#[test]
fn a_canvas_s_rules_are_whole_wherever_it_stands() {
    let Some(mut card) = card() else { return };
    for scale in SCALES {
        let pixels = Pixels(Some(scale));
        let thickness = (pixels.line(1.0) * scale).round() as usize;
        for step in 0..12 {
            let at = 3.0 + step as f32 * 0.37;
            let about = format!("at {at} pt, scale {scale}");
            let canvas = Canvas::new(pixels, Rules(pixels)).width(SIDE).height(SIDE);
            let placed = iced::widget::container(canvas).padding(iced::Padding {
                top: at,
                left: at,
                ..iced::Padding::ZERO
            });
            let shot = shot(
                &mut card,
                placed,
                scale,
                Size::new(100.0, 100.0),
                Vector::ZERO,
            );
            let across = &shot[((at + 10.0) * scale) as usize];
            let down: Vec<u8> = (shot.iter())
                .skip(((at + 35.0) * scale) as usize)
                .map(|row| row[((at + 2.0) * scale) as usize])
                .collect();
            for pixels in [across, &down] {
                let lines = lines(pixels, &about);
                assert_eq!(lines.len(), RULES, "{about}: {lines:?}");
                assert!(
                    lines.iter().all(|line| line.1 == thickness),
                    "{about}: {lines:?}"
                );
            }
        }
    }
}

#[test]
fn what_scrolls_moves_by_whole_pixels() {
    let Some(mut card) = card() else { return };
    for scale in SCALES {
        let pixels = Pixels(Some(scale));
        for scrolled in [0.0, 1.0, 10.0, 25.0, 33.0] {
            let canvas = Canvas::new(pixels, Rules(pixels)).width(SIDE).height(SIDE);
            let list = crate::control::viewport::scrolled(pixels, canvas, |shown| {
                iced::widget::scrollable(shown)
                    .direction(iced::widget::scrollable::Direction::Horizontal(
                        iced::widget::scrollable::Scrollbar::hidden(),
                    ))
                    .id(SCROLLED)
                    .width(40.0)
            });
            let size = Size::new(100.0, 100.0);
            let shot = shot(&mut card, list, scale, size, Vector::new(scrolled, 0.0));
            let about = format!("scrolled {scrolled}, scale {scale}");
            let row = &shot[(10.0 * scale) as usize][..(40.0 * scale) as usize - 1];
            let first = (1..=RULES).map(|rule| rule as f32 * PITCH - scrolled);
            let first = first.into_iter().find(|&at| at > 2.0).unwrap() * scale;
            let lines = lines(row, &about);
            let near = |line: &&(usize, usize)| (line.0 as f32 - first).abs() <= 2.0;
            assert!(
                lines.iter().any(|line| near(&line)),
                "{about}: {first} in {lines:?}"
            );
        }
    }
}

/// Cells `CELL` points apart, with a gap of a point after each, across and down.
#[derive(Clone, Copy)]
struct Cells(Pixels);
const CELL: f32 = 9.6;
const CELLS: usize = 8;

impl canvas::Program<()> for Cells {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, self.0, bounds.size());
        for (across, down) in (0..CELLS).flat_map(|a| (0..CELLS).map(move |d| (a, d))) {
            let at = Point::new(across as f32 * CELL, down as f32 * CELL);
            let area = Rectangle::new(at, Size::new(CELL - 1.0, CELL - 1.0));
            let cell = frame.pixels().cell(area, Size::new(1.0, 1.0));
            frame.fill_rectangle(cell.position(), cell.size(), INK);
        }
        vec![frame.into_geometry()]
    }
}

#[test]
fn the_gaps_of_a_grid_are_all_as_wide() {
    let Some(mut card) = card() else { return };
    for scale in SCALES {
        let pixels = Pixels(Some(scale));
        let gap = (pixels.line(1.0) * scale).round() as usize;
        let canvas = Canvas::new(pixels, Cells(pixels)).width(SIDE).height(SIDE);
        let shot = shot(
            &mut card,
            canvas,
            scale,
            Size::new(SIDE, SIDE),
            Vector::ZERO,
        );
        let middle = (4.0 * scale) as usize;
        let down: Vec<u8> = shot.iter().map(|row| row[middle]).collect();
        for pixels in [&shot[middle], &down] {
            let cells = lines(pixels, &format!("scale {scale}"));
            assert_eq!(cells.len(), CELLS, "scale {scale}: {cells:?}");
            for two in cells.windows(2) {
                let between = two[1].0 - (two[0].0 + two[0].1);
                assert_eq!(between, gap, "scale {scale}: {cells:?}");
            }
        }
    }
}

/// The app's theme at `scale`, with its rules in `INK`.
fn theme_at(scale: f32) -> crate::control::Theme {
    let mut theme = crate::control::LIVE_DARK;
    theme.pixels = Pixels(Some(scale));
    theme.row_rule = INK;
    theme
}

#[test]
fn rules_between_rows_are_whole_and_none_is_missing() {
    use crate::control::rule::{Axis, Level, rule, rule_sized};
    let Some(mut card) = card() else { return };
    for scale in SCALES {
        let theme = theme_at(scale);
        for (points, step) in [(1.0, 7.3), (1.0, 5.0), (2.0, 6.7)] {
            let rows = (0..RULES).flat_map(|_| {
                let rule = if points == 1.0 {
                    rule(&theme, Axis::Horizontal, Level::Group)
                } else {
                    rule_sized(&theme, Axis::Horizontal, Level::Group, points)
                };
                [iced::widget::Space::new().height(step).into(), rule]
            });
            let rows = iced::widget::column(rows).width(20.0);
            let shot = shot(&mut card, rows, scale, Size::new(20.0, 100.0), Vector::ZERO);
            let down: Vec<u8> = shot.iter().map(|row| row[5]).collect();
            let about = format!("{points} pt every {step}, scale {scale}");
            let lines = lines(&down, &about);
            let thickness = (theme.pixels.line(points) * scale).round() as usize;
            assert_eq!(lines.len(), RULES, "{about}: {lines:?}");
            assert!(
                lines.iter().all(|line| line.1 == thickness),
                "{about}: {lines:?}"
            );
        }
    }
}

#[test]
fn a_frame_is_as_thick_on_every_side() {
    let Some(mut card) = card() else { return };
    for scale in SCALES {
        let theme = theme_at(scale);
        let thickness = (theme.pixels.line(1.0) * scale).round() as usize;
        for step in 0..12 {
            let at = 3.0 + step as f32 * 0.37;
            let framed = iced::widget::container(iced::widget::Space::new())
                .width(30.3)
                .height(20.7)
                .style(move |_| iced::widget::container::Style {
                    border: iced::Border {
                        color: INK,
                        width: theme.pixels.line(1.0),
                        ..Default::default()
                    },
                    ..Default::default()
                });
            let placed = iced::widget::container(framed).padding(iced::Padding {
                top: at,
                left: at,
                ..iced::Padding::ZERO
            });
            let shot = shot(
                &mut card,
                placed,
                scale,
                Size::new(50.0, 40.0),
                Vector::ZERO,
            );
            let down: Vec<u8> = (shot.iter())
                .map(|row| row[((at + 15.0) * scale) as usize])
                .collect();
            for pixels in [&shot[((at + 10.0) * scale) as usize], &down] {
                let about = format!("at {at}, scale {scale}");
                let sides = lines(pixels, &about);
                assert_eq!(sides.len(), 2, "{about}: {sides:?}");
                assert!(
                    sides.iter().all(|side| side.1 == thickness),
                    "{about}: {sides:?}"
                );
            }
        }
    }
}

/// A strip's meter of lit bands.
struct Bands(crate::control::Theme, usize);

impl Bands {
    fn meter(&self) -> crate::control::Meter {
        use crate::control::meter_bands::{BandKind, BandMark};
        let band = BandMark {
            kind: BandKind::Parameter,
            flow: 0.5,
            column: 0.5,
            foot: 1.0,
        };
        crate::control::Meter::bands(&self.0, vec![band; self.1], Default::default())
    }
}

impl canvas::Program<()> for Bands {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        use crate::control::{ControlKind, Interaction, State};
        let meter = self.meter();
        let look = meter.look(&self.0, State::default(), Interaction::Idle);
        let mut frame = Frame::new(renderer, self.0.pixels, bounds.size());
        meter.paint(&mut frame, Rectangle::with_size(bounds.size()), &look);
        vec![frame.into_geometry()]
    }
}

#[test]
fn a_meter_s_bands_are_alike_and_the_pointer_finds_the_one_it_is_on() {
    use crate::control::ControlKind;
    use crate::control::meter::{BOX_HEIGHT, BOX_WIDTH};
    let Some(mut card) = card() else { return };
    let size = Size::new(BOX_WIDTH, BOX_HEIGHT);
    for scale in SCALES {
        for count in [1, 9, 15, 17] {
            let theme = theme_at(scale);
            let meter = Bands(theme, count).meter();
            let canvas = Canvas::new(theme.pixels, Bands(theme, count))
                .width(size.width)
                .height(size.height);
            let shot = shot(&mut card, canvas, scale, size, Vector::ZERO);
            // Low in the bars, clear of the feet.
            let row = &shot[((size.height - 12.0) * scale) as usize];
            let bar = *row.iter().max().unwrap();
            // The well's own edge aside.
            let marked: Vec<u8> = row
                .iter()
                .map(|&b| if b == bar { 255 } else { 0 })
                .collect();
            let about = format!("{count} bands, scale {scale}");
            let bars = lines(&marked, &about);
            assert_eq!(bars.len(), count, "{about}: {bars:?}");
            assert!(
                bars.iter().all(|one| one.1 == bars[0].1),
                "{about}: {bars:?}"
            );
            for (band, (from, thickness)) in bars.into_iter().enumerate() {
                for pixel in [from, from + thickness - 1] {
                    let point = Point::new((pixel as f32 + 0.5) / scale, size.height - 12.0);
                    let found = meter.part_at(Rectangle::with_size(size), point);
                    assert_eq!(found, Some(band), "{about}, pixel {pixel}");
                }
            }
        }
    }
}

/// Fills all it is given.
struct Full(Pixels);

impl canvas::Program<()> for Full {
    type State = ();
    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, self.0, bounds.size());
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), INK);
        vec![frame.into_geometry()]
    }
}

#[test]
fn a_canvas_and_a_box_beside_it_begin_and_end_on_the_same_pixels() {
    let Some(mut card) = card() else { return };
    for scale in SCALES {
        let pixels = Pixels(Some(scale));
        for step in 0..12 {
            let at = 3.0 + step as f32 * 0.37;
            let (width, height) = (12.0, 19.0);
            let drawn = Canvas::new(pixels, Full(pixels))
                .width(width)
                .height(height);
            let boxed = iced::widget::container(iced::widget::Space::new())
                .width(width)
                .height(height)
                .style(|_| iced::widget::container::background(INK));
            let both = iced::widget::row![drawn, iced::widget::Space::new().width(10.0), boxed];
            let placed = iced::widget::container(both).padding(iced::Padding::ZERO.top(at));
            let shot = shot(
                &mut card,
                placed,
                scale,
                Size::new(40.0, 30.0),
                Vector::ZERO,
            );
            let column =
                |x: f32| -> Vec<u8> { shot.iter().map(|row| row[(x * scale) as usize]).collect() };
            let about = format!("at {at}, scale {scale}");
            let (drawn, boxed) = (lines(&column(6.0), &about), lines(&column(28.0), &about));
            assert_eq!(drawn, boxed, "{about}");
        }
    }
}
