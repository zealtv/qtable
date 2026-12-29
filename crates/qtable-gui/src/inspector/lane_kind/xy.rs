//! The XY pad's lane: a path over the pad, X and Y in rows of their own.
use super::{Choice, Figures, LaneKind, Parts};
use crate::control::pixels::Frame;
use crate::control::{Theme, xy_pad};
use iced::widget::canvas::{Path, Stroke};
use iced::{Color, Rectangle};
use qtable_engine::model::{Figure, Way};

pub(super) struct Xy;

impl LaneKind for Xy {
    fn rows(&self) -> &'static [&'static str] {
        &["X", "Y"]
    }

    fn shared_ink(&self, theme: &Theme, number: usize, ink: Color) -> Color {
        // Overridden, both go grey together: the letters still tell them apart.
        if number == 0 || ink == theme.automation_disabled {
            ink
        } else {
            theme.automation_mouse_over
        }
    }

    fn ground(&self, frame: &mut Frame, theme: &Theme, bounds: Rectangle) {
        xy_pad::quartered(frame, bounds, theme);
    }

    fn room(&self, bounds: Rectangle) -> Option<xy_pad::Room> {
        Some(xy_pad::Room::of(bounds))
    }

    fn picture(&self, frame: &mut Frame, theme: &Theme, bounds: Rectangle, at: Parts) {
        xy_pad::picture(frame, bounds, theme, [at[0], at[1]]);
    }

    fn thumbnail(
        &self,
        frame: &mut Frame,
        theme: &Theme,
        bounds: Rectangle,
        runs: &[Vec<Parts>],
        ink: Color,
    ) {
        xy_pad::ground(frame, bounds, theme);
        let room = xy_pad::Room::of_picture(bounds);
        frame.with_clip(bounds, |frame| {
            for run in runs {
                let line = Path::new(|path| {
                    for (i, at) in run.iter().enumerate() {
                        let at = room.point([at[0], at[1]]);
                        if i == 0 {
                            path.move_to(at);
                        } else {
                            path.line_to(at);
                        }
                    }
                });
                frame.stroke(&line, Stroke::default().with_color(ink).with_width(1.0));
            }
        });
    }

    fn choice(&self) -> Option<Choice> {
        Some(Choice {
            label: "Path",
            help: crate::info::Id::PointPath,
            word: |way| match way {
                Way::Smooth => "Smooth",
                _ => "Corner",
            },
        })
    }

    fn figures(&self) -> Option<&'static Figures> {
        Some(&Figures {
            all: &Figure::ALL,
            heading: "Insert Shape: X and Y",
        })
    }

    fn shape_headings(&self) -> &'static [&'static str] {
        &["Insert Shape: X only", "Insert Shape: Y only"]
    }
}
