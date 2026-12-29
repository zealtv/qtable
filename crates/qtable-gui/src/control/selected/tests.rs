//! What is selected is told from its neighbours that aren't, in each theme, as drawn.
use crate::control::path_readout::box_style;
use crate::control::refused_tests::{pixels, run};
use crate::control::{LIVE_DARK, LIVE_LIGHT, Theme, device_layout, theme::contrast};
use iced::widget::{Space, container};
use iced::{Color, Element};

/// A value's box and a cell of a face, neither with anything in it.
fn thing(theme: Theme, kind: &str, selected: bool) -> Element<'static, ()> {
    let size = (60.0, 18.0);
    if kind == "cell" {
        let nothing = Space::new().into();
        return device_layout::framed(theme, nothing, size.0, size.1, selected);
    }
    container(Space::new())
        .width(size.0)
        .height(size.1)
        .style(move |_| {
            let rest = box_style(&theme);
            if selected {
                theme.selected_value(rest)
            } else {
                rest
            }
        })
        .into()
}

/// The ink of the left edge half way down, how many pixels thick each edge is, and the ink inside it.
fn edge(theme: Theme, kind: &str, selected: bool, scale: usize) -> (Color, [usize; 4], Color) {
    let (_, rows) = pixels(thing(theme, kind, selected), scale);
    let (across, down) = (rows[0].len() / 2, rows.len() / 2);
    let row = || rows[down].iter().copied();
    let column = || rows.iter().map(|row| row[across]);
    let sides = [
        run(row()),
        run(row().rev()),
        run(column()),
        run(column().rev()),
    ];
    let ink = |[r, g, b, _]: [u8; 4]| Color::from_rgb8(r, g, b);
    (ink(rows[down][0]), sides, ink(rows[down][across]))
}

#[test]
fn a_selected_edge_stands_out_from_one_at_rest_by_more_than_its_hue() {
    for ((name, theme), scale) in [("Dark", LIVE_DARK), ("Light", LIVE_LIGHT)]
        .into_iter()
        .flat_map(|theme| [(theme, 1), (theme, 2)])
    {
        for kind in ["value", "cell"] {
            let about = format!("{kind}, {name}, {scale} pixels to the point");
            let (rest, thin, _) = edge(theme, kind, false, scale);
            let (lit, sides, _) = edge(theme, kind, true, scale);
            assert_eq!(thin, [scale; 4], "{about}: at rest");
            assert_eq!(lit, theme.selection_ink, "{about}: its ink");
            let thicker = sides == [2 * scale; 4];
            let lighter = contrast(lit, rest) >= 4.5;
            assert!(
                thicker || lighter,
                "{about}: {sides:?} and {:.2} to 1",
                contrast(lit, rest)
            );
        }
    }
}

/// A piece of an address is words alone at rest, close to its edge once it is chosen.
#[test]
fn a_selected_piece_of_an_address_has_a_thin_edge_and_the_same_ground() {
    for theme in [LIVE_DARK, LIVE_LIGHT] {
        let piece = theme.selected_value(container::Style::default());
        assert_eq!(
            (piece.border.width, piece.border.color),
            (1.0, theme.selection_ink)
        );
    }
    let piece = LIVE_LIGHT.selected_value(container::Style::default());
    assert_eq!(
        piece.background,
        Some(LIVE_LIGHT.selection_background.into())
    );
}

/// In Light the value has a ground of its own too; in Dark only its edge changes.
#[test]
fn a_selected_value_stands_on_the_selections_colour_in_light() {
    let ground = |theme, selected| edge(theme, "value", selected, 1).2;
    assert_eq!(ground(LIVE_LIGHT, true), LIVE_LIGHT.selection_background);
    assert_eq!(ground(LIVE_LIGHT, false), LIVE_LIGHT.value_box);
    assert_eq!(ground(LIVE_DARK, true), LIVE_DARK.value_box);
}
