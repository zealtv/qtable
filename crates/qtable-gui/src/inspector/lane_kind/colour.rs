//! A colour's lane: a strip painted with what is sent, and a row each for hue, saturation and brightness.
//! Its control is the app's own picker, which stands beside the lane.
use super::{Choice, LaneKind, Parts};
use crate::control::Theme;
use crate::control::pixels::Frame;
use iced::{Color, Rectangle};
use qtable_engine::model::Way;

pub(super) struct Colour;

impl LaneKind for Colour {
    fn rows(&self) -> &'static [&'static str] {
        // Alpha has none: it has its strip in the picker, and its field.
        &["Hue", "Sat", "Bri"]
    }

    fn painted(&self) -> bool {
        true
    }

    fn shared_ink(&self, _: &Theme, _: usize, ink: Color) -> Color {
        ink
    }

    fn ground(&self, _: &mut Frame, _: &Theme, _: Rectangle) {}

    fn picture(&self, _: &mut Frame, _: &Theme, _: Rectangle, _: Parts) {}

    fn room(&self, _: Rectangle) -> Option<crate::control::xy_pad::Room> {
        None
    }

    fn thumbnail(&self, _: &mut Frame, _: &Theme, _: Rectangle, _: &[Vec<Parts>], _: Color) {}

    fn choice(&self) -> Option<Choice> {
        Some(Choice {
            label: "Fade",
            help: crate::info::Id::PointFade,
            word: |way| match way {
                Way::Rgb => "RGB",
                Way::WheelShort => "Wheel short",
                Way::WheelLong => "Wheel long",
                _ => "Direct",
            },
        })
    }

    fn shape_headings(&self) -> &'static [&'static str] {
        &[
            "Insert Shape: Hue only",
            "Insert Shape: Sat only",
            "Insert Shape: Bri only",
        ]
    }
}
