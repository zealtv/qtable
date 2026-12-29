//! What stands under a Surface's cells keeps clear of them: the line while it is closed, the add buttons while it
//! is open.
use super::{Picture, SCALE, scenes};
use crate::control_focus::View;
use crate::device_chain::typing_tests::Window;
use crate::drafts::{ControlId, DraftKey, SurfaceField};
use crate::style::detail;
use crate::zoom::Zoom;
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::Command;

/// How many pixels, two to the point of the screen, stand between the edge of the first cell and what is under it.
fn clear(window: &mut Window, device: qtable_engine::model::DeviceId, zoom: Zoom) -> usize {
    let pad = DraftKey::Surface(device, SurfaceField::Face(true, 0, 0));
    let scale = SCALE * zoom.factor();
    let pad = window.bounds(ControlId::field(View::Track, pad)) * scale;
    let picture = Picture::at(window, scale);
    let pixels = picture.pixels.as_chunks::<4>().0;
    let x = pad.x as usize + 10;
    let from = (pad.y + pad.height) as usize + 1;
    let down: Vec<_> = (from..from + 80)
        .map(|y| pixels[y * picture.width as usize + x])
        .collect();
    // Under the pad: the cell's ground, its edge, and the same ground again.
    let ground = window.app.theme.detail_view_background.into_rgba8();
    let runs = down.chunk_by(|a, b| a == b).filter(|run| run[0] == ground);
    runs.map(<[_]>::len)
        .nth(1)
        .expect("the ground under a cell")
}

#[test]
fn what_stands_under_the_cells_keeps_clear_of_them_open_and_closed_at_every_zoom() {
    for expanded in [false, true] {
        for &zoom in crate::zoom::OFFERED {
            let (mut app, device) = scenes::surface_of_two_arguments();
            let edit = ProjectEdit::SetDeviceExpanded { device, expanded };
            app.engine.execute(Command::Edit(edit)).unwrap();
            let _ = app.remote.set_zoom(zoom);
            crate::zoom::on_screen(&mut app, SCALE);
            // No larger than the chain needs: most of the time goes on the pixels.
            let mut window = Window::new(app).sized(iced::Size::new(1000.0, 480.0));
            let clear = clear(&mut window, device, zoom);
            // At 75 % an edge may lie half on a pixel, which is then neither colour.
            let least = (detail::CONTROL_GAP * SCALE * zoom.factor()) as usize - 1;
            assert!(clear >= least, "{expanded} at {zoom}: {clear} pixels");
        }
    }
}
