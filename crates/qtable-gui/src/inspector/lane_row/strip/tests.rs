use super::*;
use crate::control::pixels::screen_tests::{card, shot_in_colour};
use crate::control::pixels::{Canvas, Pixels};
use crate::inspector::lane_kind::tests::{glow, glowing, lit, red_orange_blue};
use crate::inspector::lane_model::tests::mixed_project;
use crate::inspector::lane_model::{EnvelopeRow, LaneModel};
use crate::inspector::lane_view::chosen_row;
use crate::inspector::point_gesture::Plot;
use qtable_engine::model::{BeatTime, ColourModel, TrackId, Way};

const PLOT: Plot = Plot {
    left: 10.0,
    top: 20.0,
    width: 384.0,
    height: 16.0,
};

fn shown(count: usize, points: Vec<Breakpoint>) -> (EnvelopeRow, Lane) {
    let project = glowing(mixed_project(), (ColourModel::Rgb, count), points);
    let clip = project.clip(TrackId(1), 0).unwrap();
    let model = LaneModel::build(&project, TrackId(1), clip);
    let row = (*chosen_row(&project, TrackId(1), &model, &glow("r"))).clone();
    let lane = row.lane(PLOT, BeatTime(3840), 240).on_strip();
    (row, lane)
}

fn inks(count: usize, points: Vec<Breakpoint>) -> Vec<Stretch> {
    let (row, lane) = shown(count, points.clone());
    stretches(&row.row.lane, &points, &lane, Some)
}

#[test]
fn every_column_shows_what_is_sent_at_its_middle_and_a_hold_is_one_stretch() {
    let points = red_orange_blue();
    let (row, lane) = shown(3, points.clone());
    let reader = row.row.lane.reader(&points);
    let stretches = inks(3, points.clone());
    assert_eq!(stretches.first().unwrap().from, PLOT.left);
    assert_eq!(stretches.last().unwrap().to, PLOT.left + PLOT.width);
    assert!(stretches.windows(2).all(|pair| pair[0].to == pair[1].from));
    for Stretch { from, ink, .. } in &stretches {
        let ticks = lane.time.unclamped_ticks_at(from + 0.5);
        let sent = reader.colour(&points, ticks).unwrap();
        assert_eq!(ink.into_rgba8(), picked(sent.rgb()).into_rgba8());
    }
    // From the first orange point to the cut, and from there to where blue fades.
    let held = |from: u64, to: u64| {
        let at = |ticks| lane.time.x(BeatTime(ticks));
        let mut wide = stretches.iter().filter(|s| s.to - s.from > 40.0);
        wide.any(|s| (s.from - at(from)).abs() <= 2.0 && (s.to - at(to)).abs() <= 2.0)
    };
    assert!(held(1440, 1920), "{stretches:?}");
    assert!(held(1920, 2880), "{stretches:?}");
}

#[test]
fn a_clear_colour_is_drawn_clear_and_a_time_of_none_not_at_all() {
    let clear = vec![lit(0, [120.0, 1.0, 1.0, 0.25], Way::Plain)];
    let inks = inks(4, clear.clone());
    assert_eq!(inks.len(), 1);
    assert_eq!(inks[0].ink, Color::from_rgba(0.0, 1.0, 0.0, 0.25));
    let (row, lane) = shown(4, clear.clone());
    let after = |ticks: f64| (ticks >= 1920.0).then_some(ticks);
    let half = stretches(&row.row.lane, &clear, &lane, after);
    assert_eq!(half[0].from, PLOT.left + PLOT.width / 2.0);
}

/// A strip on a canvas of its own.
struct Drawn {
    pixels: Pixels,
    row: EnvelopeRow,
    lane: Lane,
    points: Vec<Breakpoint>,
}

impl iced::widget::canvas::Program<()> for Drawn {
    type State = ();
    fn draw(
        &self,
        (): &(),
        renderer: &Renderer,
        _: &iced::Theme,
        bounds: Rectangle,
        _: iced::mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, self.pixels, bounds.size());
        let (theme, numbers) = (&crate::control::LIVE_DARK, &self.row.row.lane);
        paint(&mut frame, theme, numbers, &self.points, &self.lane, Some);
        vec![frame.into_geometry()]
    }
}

/// The pixels along the middle of the strip of `points`, on a screen of `scale` pixels to the point.
fn along(card: &mut Renderer, points: &[Breakpoint], scale: f32) -> Vec<[u8; 3]> {
    let (row, lane) = shown(3, points.to_vec());
    let pixels = Pixels::of(scale, 1.0);
    let drawn = Drawn {
        pixels,
        row,
        lane,
        points: points.to_vec(),
    };
    let canvas = Canvas::new(pixels, drawn).width(420.0).height(60.0);
    let size = Size::new(420.0, 60.0);
    let shot = shot_in_colour(card, canvas, scale, size, iced::Vector::ZERO);
    shot[((PLOT.top + PLOT.height / 2.0) * scale) as usize].clone()
}

const SCALES: [f32; 6] = [1.0, 2.0, 0.75, 1.25, 1.5, 3.0];

#[test]
fn a_fade_shows_at_each_pixel_what_is_sent_there() {
    let Some(mut card) = card() else { return };
    // A quarter of the clip long, 96 points.
    let fade = |way| {
        let to = lit(1440, [260.0, 0.8, 0.9, 1.0], Way::Plain);
        vec![lit(480, [20.0, 1.0, 1.0, 1.0], way), to]
    };
    let mut far = Vec::new();
    for way in [Way::Plain, Way::Rgb, Way::WheelShort, Way::WheelLong] {
        let points = fade(way);
        let (row, lane) = shown(3, points.clone());
        let reader = row.row.lane.reader(&points);
        for scale in SCALES {
            let mut worst = (0.0, 0.0);
            for (x, shown) in along(&mut card, &points, scale).iter().enumerate() {
                let at = (x as f32 + 0.5) / scale;
                if at < PLOT.left + 1.0 || at > PLOT.left + PLOT.width - 1.0 {
                    continue;
                }
                let ticks = lane.time.unclamped_ticks_at(at);
                let sent = reader.colour(&points, ticks).unwrap().rgb();
                for (shown, sent) in shown.iter().zip(sent) {
                    let off = (f64::from(*shown) - sent * 255.0).abs();
                    if off > worst.0 {
                        worst = (off, at);
                    }
                }
            }
            if worst.0 > 4.0 {
                far.push(format!("{worst:.1?} by {way:?}, scale {scale}"));
            }
        }
    }
    assert!(far.is_empty(), "(off, at): {far:#?}");
}

#[test]
fn a_cut_is_one_hard_edge_at_every_scale() {
    let Some(mut card) = card() else { return };
    // On a column's edge, and inside one.
    for cut in [960, 963, 965, 968] {
        let points = vec![
            lit(0, [0.0, 1.0, 1.0, 1.0], Way::Plain),
            lit(cut, [0.0, 1.0, 1.0, 1.0], Way::Plain),
            lit(cut, [240.0, 1.0, 1.0, 1.0], Way::Plain),
        ];
        for scale in SCALES {
            let row = along(&mut card, &points, scale);
            let inside = |at: f32| (at * scale) as usize;
            let row = &row[inside(PLOT.left + 2.0)..inside(PLOT.left + PLOT.width - 2.0)];
            let blue = row.iter().filter(|ink| **ink == [0, 0, 255]).count();
            let red = row.iter().take_while(|ink| **ink == [255, 0, 0]).count();
            assert!(red > 0 && blue > 0, "scale {scale}, cut at {cut}");
            assert_eq!(red + blue, row.len(), "scale {scale}, cut at {cut}");
        }
    }
}
