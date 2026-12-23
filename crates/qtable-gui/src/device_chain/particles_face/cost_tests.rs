//! A measurement, not a check: what a frame costs while 64 points move on a Particles face, closed and open. Run by
//! hand, in release, because a debug build says nothing about speed:
//!
//! ```text
//! cargo test -p qtable-gui --features dev-hooks --release points_cost -- --ignored --nocapture
//! ```
//!
//! Each frame takes in a new view in which every point has moved, as the GUI's tick does, then builds the
//! device's widgets, lays them out in the tree kept from the frame before and draws them on the test
//! renderer. Turning the drawing into pixels is the graphics card's work in the app and is left out.
use super::tests::{app_with_particles, collapse, set, view_of};
use crate::control_focus::View;
use iced::advanced::widget::Tree;
use iced::advanced::{Layout, layout, mouse, renderer};
use iced::{Rectangle, Size};
use qtable_engine::model::{ParticleMotion, ParticleParameter as P};
use qtable_engine::points::ViewRead;
use std::time::Instant;

/// A moving point changes no word on the face, so a frame after the first measures and shapes none.
#[test]
fn while_points_move_a_frame_shapes_no_text() {
    use crate::control::measure::shaped::count;
    let renderer = crate::grid::test_renderer();
    let (mut app, id) = app_with_particles();
    collapse(&mut app, id);
    app.snapshot.playing = true;
    let mut tree = Tree::empty();
    let mut frame = |x: f32| {
        let view = ViewRead::View(view_of(x as u64, &[(x, 4.0, 0.7), (5.0, x, 0.7)]));
        assert!(app.points.absorb(id, view), "the points moved");
        let before = count();
        let device = app.project().device(id).unwrap().1;
        let mut widget = super::super::frame::device(&app, device, View::Track);
        tree.diff(&widget);
        let limits = layout::Limits::new(Size::ZERO, DRAWN);
        let _ = widget.as_widget_mut().layout(&mut tree, &renderer, &limits);
        count() - before
    };
    assert!(frame(1.0) > 0, "the line reads its message");
    assert_eq!([frame(2.0), frame(3.0)], [0, 0]);
}

const FRAMES: usize = 2000;
const WARM_UP: usize = 100;
const DRAWN: Size = Size::new(2000.0, 200.0);

#[test]
#[ignore = "a measurement, not a check: see the module's comment for how to run it"]
fn points_cost_while_64_of_them_move() {
    for open in [false, true] {
        println!("{}", if open { "open" } else { "closed" });
        points_cost(open);
    }
}

fn points_cost(open: bool) {
    let mut renderer = crate::grid::test_renderer();
    let (mut app, id) = app_with_particles();
    if !open {
        collapse(&mut app, id);
    }
    set(&mut app, id, P::Count, 64.0);
    // Drift is measured again after the others, to show that the order makes no difference.
    for motion in ParticleMotion::ALL
        .into_iter()
        .chain([ParticleMotion::Drift])
    {
        set(&mut app, id, P::Motion, motion as usize as f64);
        // After every edit: one reads the snapshot anew from an engine that isn't playing, and a face that
        // is held says less than one that sends.
        app.snapshot.playing = true;
        let mut tree = Tree::empty();
        let mut micros = Vec::new();
        for frame in 0..WARM_UP + FRAMES {
            let turn = frame as f32 * 0.02;
            let points: Vec<_> = (0..64)
                .map(|n| {
                    let angle = turn + n as f32 * 0.7;
                    (5.0 + 3.0 * angle.cos(), 4.0 + 3.0 * angle.sin(), 0.7)
                })
                .collect();
            let view = ViewRead::View(view_of(frame as u64, &points));
            assert!(app.snapshot.playing);
            let started = Instant::now();
            assert!(app.points.absorb(id, view), "the points moved");
            let device = app.project().device(id).unwrap().1;
            let mut widget = super::super::frame::device(&app, device, View::Track);
            tree.diff(&widget);
            let limits = layout::Limits::new(Size::ZERO, DRAWN);
            let node = widget.as_widget_mut().layout(&mut tree, &renderer, &limits);
            widget.as_widget().draw(
                &tree,
                &mut renderer,
                &iced::Theme::Dark,
                &renderer::Style::default(),
                Layout::new(&node),
                mouse::Cursor::Unavailable,
                &Rectangle::with_size(DRAWN),
            );
            if frame >= WARM_UP {
                micros.push(started.elapsed().as_secs_f64() * 1e6);
            }
            iced::advanced::Renderer::reset(&mut renderer, Rectangle::with_size(DRAWN));
        }
        micros.sort_by(f64::total_cmp);
        let at = |p: f64| micros[((micros.len() as f64 - 1.0) * p).round() as usize];
        println!(
            "{motion:?}: median {:4.0} us   p95 {:4.0} us",
            at(0.5),
            at(0.95)
        );
    }
}
